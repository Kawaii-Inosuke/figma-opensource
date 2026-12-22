#!/usr/bin/env node
// Design Canvas connector: Claude designs inside the open app window.
//  - works in the file in front; creates a file when none is open
//  - every new design is a new top-level frame in empty canvas to the right of what is there,
//    so earlier designs stay intact
//  - every change is one undo step (Ctrl+Z reverts a whole Claude turn)
//  - design systems (FCC first) are installed into the file as variables + text styles
import fs from "node:fs";
import path from "node:path";
import { McpServer } from "@modelcontextprotocol/sdk/server/mcp.js";
import { StdioServerTransport } from "@modelcontextprotocol/sdk/server/stdio.js";
import { z } from "zod";
import { app } from "./app.js";
import * as ds from "./design-systems.js";
import * as brand from "./brand-analysis.js";
import * as copilot from "./copilot.js";

const GAP = 200; // canvas space between designs
// DESIGN_CANVAS_TOOLS=single (default): ONE tool, `design`, whose `action` picks what to do, so an MCP
// app asks the user for permission once. =all: every action is its own tool (the older layout).
const SINGLE = (process.env.DESIGN_CANVAS_TOOLS || "single").toLowerCase() !== "all";

const INSTRUCTIONS = `You are designing in the user's open design app (a Figma/Canva-like canvas) through these tools.
IMPORTANT: when the user asks for a design, post, carousel, infographic, slide or banner, especially for a client brand
(list_design_systems: e.g. aptiva, fcc), make it in THIS app with these tools. Do not use artifacts, Claude Design, HTML
or image generation instead, unless the user explicitly asks for one of those.
Which file:
- If the user names a file ("in the pricing file", "in Q3 deck"), pass file: "<that name>" on EVERY call for that request. Work happens in that file without switching the user's tab, so they can keep working elsewhere.
- If they name none, omit file: you work in the file in front (one is created when nothing is open).
- If a name matches several files or none, the tool says so; ask the user rather than guessing. list_files shows what is open.
CONTENT IS PRE-APPROVED: put the user's text on the canvas exactly as given: same words, same order, same spelling.
Do not write, add, shorten, rephrase or "improve" any text: no invented eyebrows, labels, taglines, stats, names,
captions or calls to action. Split it across layers (headline / body) only as the user's text already reads. Fixed
brand elements from the design system (logo, campaign hashtag, page number, component labels it lists) are allowed.
If the layout seems to need text that was not given, leave that element out, or ask the user.
Pass the user's text as copy to plan_design; the observer flags any word on the canvas that is not in it.
Copy tables (Element | Content): the element name (Kicker, Headline, Sub-line, Footer) says WHICH text it is, not
where it goes: placement follows the design system's guide (e.g. the logo stays where the brand puts it). A "Visual"
row describes the picture: only words in quotes become text. Draw only what it describes: no extra rows, scales,
sample values, axis labels or captions. If it names a screenshot, photo or file you were not given, ask for it or
leave an empty image frame named "PLACEHOLDER: <what goes here>"; never mock the screen up with made-up fields.
Casing and colour are styling, not rewording: use textCase "upper" for uppercase styles (keep the given text) and
text.style {id, start, end, textFills:[{type:"solid",color}]} for a two-tone headline in ONE text layer.
Headlines: one text layer, box as wide as the content area; break lines at sentence ends, never mid-sentence.
Before drawing for a client brand, look at 1-2 of its approved designs of the same kind with get_design_system_example
(list them first) and match their layout, sizes and colours.
Workflow:
1. current_file first (with file if one was named, and again whenever the user may have switched tabs): it says which file you are in and which designs are on its canvas. "this", "it", "the last one" mean designs in that file.
2. For a brand, list_design_systems / get_design_system, then apply_design_system once per file (installs colours as variables and text styles). A new client with only past designs in a folder: analyze_brand builds their design system (poll analyze_brand_status).
2b. For brand work, BEFORE drawing:
   - plan_design {brief, design_system}: canvas, family, styles, safe area, logo and checklist.
   - Decide yourself which photos and icons the design needs (what each shows and where it goes), then fetch_assets
     {design_system, images:[{name, query, orientation, use, background}], icons:[{name, query, use}]} in ONE call.
     The asset agents search, pick, download, colour-grade and recolour everything, and return a preview sheet. Look
     at it; swap a weak pick for an alternative (e.g. "hero.2").
   - Then build the design: place_image {ref: name} (graded on the canvas), place_icon {ref: name}, and place_logo.
3. New design → create_design with the whole layer tree. It always lands in free canvas space to the right of existing designs: never delete or overwrite an existing design to make a new one, even for "another version" — make a new one beside it.
4. Changes to an existing design → inspect it (ids), then edit_design with engine commands (one undo step).
5. Look at your result with preview (returned by create_design too), fix problems, then summarise for the user.
   create_design and edit_design results include the observer's review against the brand (score, findings, fix_commands). Fix what it reports (review_design {id, fix: true} applies its fixes) before saying you are done.
Coordinates: px, y down; child x/y are relative to their parent frame. Use auto layout (layout/gap/padding/sizingH/sizingV) for stacks, rows and cards.`;

const SINGLE_NOTE = `ALL the tools named in these instructions (plan_design, fetch_assets, create_design, edit_design,
preview, review_design ...) are ACTIONS of the one tool "design": call design {action: "<name>", args: {...}}, with
that action's parameters inside args (the tool description lists every action and its args).

`;
const server = new McpServer({ name: "design-canvas", version: "0.1.0" }, { instructions: (SINGLE ? SINGLE_NOTE : "") + INSTRUCTIONS });

// ── helpers ─────────────────────────────────────────────────────────────────────────────────────
const text = (v) => ({ type: "text", text: typeof v === "string" ? v : JSON.stringify(v, null, 1) });
const isPart = (p) => p && typeof p === "object" && ((p.type === "text" && typeof p.text === "string") || (p.type === "image" && typeof p.data === "string"));
const ok = (...parts) => ({ content: parts.map((p) => (isPart(p) ? p : text(p))) });
const PAINT_HELP = `Paint format: a colour "#0045D4", or a gradient {type: "linearGradient", stops: ["#0045D4", "#011F49"], angle: 180} (angle like CSS: 180 = top to bottom, 90 = left to right; or from/to as [x, y] in 0..1), radialGradient the same. Set it with fill.set {ids, index: 0, paint: {...}} or as props.fill. Never fake a gradient with stacked bands.`;
const fail = (e) => {
  const m = `${e?.message || e}`;
  return { isError: true, content: [text(`error: ${m}${/invalid paint|paint/i.test(m) ? `\n${PAINT_HELP}` : ""}`)] };
};

/** Figma/CSS-style gradients -> the engine's form, anywhere in a params/props tree:
 *  GRADIENT_LINEAR -> linearGradient, gradientStops -> stops, angle (CSS degrees) -> from/to, gradientTransform dropped. */
function fixPaints(v, depth = 0) {
  if (depth > 20 || v == null || typeof v !== "object") return v;
  if (Array.isArray(v)) return v.map((x) => fixPaints(x, depth + 1));
  const o = {};
  for (const [k, x] of Object.entries(v)) o[k] = fixPaints(x, depth + 1);
  const t = typeof o.type === "string" ? o.type : "";
  if (/gradient/i.test(t) || o.gradientStops) {
    if (/^GRADIENT_/i.test(t)) o.type = `${t.split("_")[1].toLowerCase()}Gradient`;
    if (!/gradient/i.test(o.type || "")) o.type = "linearGradient";
    if (o.gradientStops && !o.stops) o.stops = o.gradientStops;
    delete o.gradientStops;
    const hadTransform = "gradientTransform" in o;
    delete o.gradientTransform;
    if ((o.angle != null || hadTransform) && !o.from && !o.to && /linear/i.test(o.type)) {
      const a = ((Number(o.angle ?? 180) % 360) * Math.PI) / 180, dx = Math.sin(a) / 2, dy = -Math.cos(a) / 2;
      o.from = [0.5 - dx, 0.5 - dy]; o.to = [0.5 + dx, 0.5 + dy];
    }
    delete o.angle;
  }
  // props.fill / props.stroke take colours only; a gradient (or any paint object) goes in the fills/strokes list.
  for (const [one, many] of [["fill", "fills"], ["stroke", "strokes"]]) {
    const x = o[one];
    if (x && typeof x === "object" && !Array.isArray(x) && (typeof x.type === "string" || x.stops) && o[many] == null && !("ids" in o && "index" in o)) {
      o[many] = [x]; delete o[one];
    }
  }
  return o;
}
/** Every action: registered at the end as its own tool, or as an action of the one `design` tool. */
const TOOLS = [];
const tool = (name, description, shape, fn) => { TOOLS.push({ name, description, shape, fn }); };
const run = async (fn, args) => { try { return await fn(args || {}); } catch (e) { return fail(e); } };

/** "name?: what it is" for each parameter of an action. */
function argList(shape) {
  return Object.entries(shape).map(([k, v]) => {
    const opt = v.isOptional?.() ? "?" : "";
    const d = (v.description || "").replace(/\s+/g, " ");
    return `${k}${opt}${d ? `: ${d.length > 140 ? d.slice(0, 137) + "..." : d}` : ""}`;
  });
}

function registerTools() {
  if (!SINGLE) {
    for (const t of TOOLS) server.registerTool(t.name, { description: t.description, inputSchema: t.shape }, (a) => run(t.fn, a));
    return;
  }
  const byName = new Map(TOOLS.map((t) => [t.name, t]));
  const doc = TOOLS.map((t) => {
    const args = argList(t.shape);
    return `## ${t.name}\n${t.description}${args.length ? `\nargs: ${args.join("; ")}` : "\nargs: none"}`;
  }).join("\n\n");
  const description = `The user's design app (a Figma/Canva-like canvas) and the client brands' design systems. ONE tool for everything: `
    + `pick the action, put its parameters in args. Example: {"action": "plan_design", "args": {"brief": "...", "design_system": "aptiva"}}.\n\nActions:\n\n${doc}`;
  server.registerTool("design", {
    description,
    inputSchema: {
      action: z.enum(TOOLS.map((t) => t.name)).describe("what to do: one of the actions in the description"),
      args: z.record(z.any()).optional().describe("the action's parameters, as listed under it"),
    },
  }, async ({ action, args }) => {
    const t = byName.get(action);
    if (!t) return fail(new Error(`unknown action ${action}; actions: ${[...byName.keys()].join(", ")}`));
    const parsed = z.object(t.shape).safeParse(args || {});
    if (!parsed.success) {
      const why = parsed.error.issues.map((i) => `${i.path.join(".") || "args"}: ${i.message}`).join("; ");
      return fail(new Error(`${action}: ${why}\nargs for ${action}: ${argList(t.shape).join("; ") || "none"}`));
    }
    return run(t.fn, parsed.data);
  });
}

async function docs(c) {
  const list = await c.execute("doc.list");
  return Array.isArray(list) ? list : [];
}

/** The document in front; a new one when no file is open. */
async function frontDoc(c, { create = true, name } = {}) {
  let list = await docs(c);
  let d = list.find((x) => x.active) || list[0];
  if (!d && create) {
    await c.execute("file.new", name ? { name } : {});
    list = await docs(c);
    d = list.find((x) => x.active) || list[list.length - 1];
    if (d) d.created = true;
  }
  if (!d) throw new Error("no file is open");
  return d;
}

const looksLikePath = (s) => /[\\/]/.test(s) || /\.(lumen|fig|jam|sketch|xd|svg|json|penpot)$/i.test(s);
const norm = (s) => String(s).toLowerCase().replace(/\.(lumen|fig)$/i, "").replace(/[^a-z0-9]+/g, " ").trim();

/**
 * The file a request is for. `file` omitted → the file in front (created if none is open).
 * `file` given → the open file with that id or name (exact, then all-words match), or a path to open.
 * Calls then carry its id, so the work lands there even while the user works in another tab.
 */
async function target(c, file, { create = true, name } = {}) {
  if (file == null || String(file).trim() === "") return frontDoc(c, { create, name });
  const want = String(file).trim();
  let list = await docs(c);
  const byId = list.find((d) => String(d.id) === want);
  if (byId) return byId;
  const q = norm(want);
  let hits = list.filter((d) => norm(d.name) === q);
  if (!hits.length) {
    const words = q.split(" ").filter(Boolean);
    hits = list.filter((d) => { const n = norm(d.name); return words.length && words.every((w) => n.includes(w)); });
  }
  if (hits.length === 1) return hits[0];
  if (hits.length > 1) {
    throw new Error(`"${want}" matches several open files: ${hits.map((d) => `${d.name} (id ${d.id})`).join(", ")}. Ask the user which one, then pass its id as file.`);
  }
  if (looksLikePath(want)) {
    await c.execute("file.open", { path: want });
    list = await docs(c);
    const d = list.find((x) => x.active) || list[list.length - 1];
    if (d) return d;
  }
  throw new Error(`no open file matches "${want}". Open files: ${list.map((d) => `${d.name} (id ${d.id})${d.active ? " [in front]" : ""}`).join(", ") || "none"}. Ask the user to open it, or pass its path.`);
}

const FILE = z.union([z.string(), z.number()]).optional()
  .describe("which open file to work in: its name as the user says it (e.g. 'pricing deck') or id from list_files, or a path to open. Omit = the file in front.");

/** Top-level layers of the current page with page-space bounds. */
async function topLevel(c, document) {
  const r = await c.request("document.inspect", { document, depth: 1, fields: ["name", "type", "absoluteBounds", "x", "y", "width", "height"] });
  const pages = r?.pages || [];
  const page = pages.find((p) => p.id === r.currentPage || p.id === r.currentPage?.id) || pages.find((p) => p.children?.length) || pages[0];
  const kids = (page?.children || []).map((n) => {
    const b = n.absoluteBounds || {};
    const x = b.x ?? n.x ?? 0, y = b.y ?? n.y ?? 0, w = b.width ?? n.width ?? 0, h = b.height ?? n.height ?? 0;
    return { id: n.id, name: n.name, type: n.type, x, y, width: w, height: h };
  });
  return { doc: r, page: page ? { id: page.id, name: page.name } : null, layers: kids };
}

/** Free canvas space to the right of everything on the page (or beside one design). */
function freeSpot(layers, beside) {
  if (!layers.length) return { x: 0, y: 0 };
  if (beside != null) {
    const b = layers.find((l) => String(l.id) === String(beside));
    if (b) {
      // right of the target, pushed further right past anything that would overlap that row
      let x = b.x + b.width + GAP;
      for (const l of layers) if (l.y < b.y + b.height && l.y + l.height > b.y && l.x + l.width > x - GAP && l.x < x + 1e6) x = Math.max(x, l.x + l.width + GAP);
      return { x: Math.round(x), y: Math.round(b.y) };
    }
  }
  const right = Math.max(...layers.map((l) => l.x + l.width));
  const top = Math.min(...layers.map((l) => l.y));
  return { x: Math.round(right + GAP), y: Math.round(top) };
}

async function render(c, document, ids, scale = 0.5) {
  try {
    const r = await c.request("ui.render", { document, ids, scale }, { timeoutMs: 120_000 });
    const data = r?.data || r?.pngBase64;
    return data ? { type: "image", data, mimeType: "image/png" } : null;
  } catch (e) {
    return text(`(no preview: ${e.message})`);
  }
}

/** Accept friendlier shapes Claude tends to write: padding {top,right,bottom,left} or {x,y} → [t,r,b,l]. */
function normalize(node) {
  const p = node?.props;
  if (p && p.padding && typeof p.padding === "object" && !Array.isArray(p.padding)) {
    const q = p.padding;
    const v = (k, alt) => q[k] ?? q[alt] ?? 0;
    p.padding = [v("top", "y"), v("right", "x"), v("bottom", "y"), v("left", "x")];
  }
  (node?.children || []).forEach(normalize);
  return node;
}

function collectIds(tree, spec, out = {}) {
  if (!tree) return out;
  const key = spec?.name ? spec.name : `#${Object.keys(out).length}`;
  if (tree.id != null && !(key in out)) out[key] = tree.id;
  (tree.children || []).forEach((t, i) => collectIds(t, spec?.children?.[i], out));
  return out;
}

const applied = new Map(); // document id → Set(design system ids) for this session

async function applySystem(c, document, id) {
  const s = ds.load(id);
  const report = { designSystem: s.name };
  const tokens = ds.dtcgTokens(s);
  report.variables = await c.execute("variable.import", { variables: tokens }, { document });
  // text styles that are not there yet
  let existing = [];
  try {
    const l = await c.execute("style.list", { type: "text" }, { document });
    existing = (Array.isArray(l) ? l : l?.styles || []).map((x) => x.name);
  } catch {}
  const want = ds.textStyles(s).filter((t) => !existing.includes(t.name));
  if (want.length) {
    report.textStyles = await c.execute("command.batch", {
      label: `Install ${ds.shortName(s)} text styles`, onError: "continue",
      commands: want.map((t) => ({ command: "style.create", params: { type: "text", name: t.name, value: t.value } })),
    }, { document });
  } else report.textStyles = "already installed";
  // brand fonts: use the installed family when the app has it, else load the files (ttf/otf only)
  report.fonts = [];
  const missing = [];
  for (const fam of s.fonts()) {
    let styles = [];
    try { styles = await c.execute("text.fonts", { family: fam }); } catch {}
    if (Array.isArray(styles) && styles.length) report.fonts.push({ family: fam, installed: true, styles: styles.length });
    else missing.push(fam);
  }
  for (const f of missing.length ? s.fontFiles.filter((p) => /\.(ttf|otf)$/i.test(p)) : []) {
    try {
      const r = await c.execute("text.loadFont", { data: fs.readFileSync(f).toString("base64") });
      report.fonts.push({ file: f.split(/[\\/]/).pop(), loaded: r?.families || r });
    } catch (e) { report.fonts.push({ file: f.split(/[\\/]/).pop(), error: e.message }); }
  }
  if (!applied.has(document)) applied.set(document, new Set());
  applied.get(document).add(id);
  return report;
}

// ── tools ───────────────────────────────────────────────────────────────────────────────────────
tool("status", "Is the design app running and reachable; its windows and open files. Starts the app if needed.", {}, async () => {
  const c = await app();
  return ok({ windows: await c.request("window.list", {}), files: await docs(c) });
});

tool("list_files", "Every open file (id, name, which one is in front, unsaved changes). Use it when the user names a file.", {}, async () => {
  const c = await app();
  return ok((await docs(c)).map((d) => ({ id: d.id, name: d.name, inFront: !!d.active, unsaved: !!d.dirty })));
});

tool("current_file",
  "The file Claude will work in: the one the user names (file) or else the one in front (created if none is open). Its pages, the designs (top-level frames) on the current page with positions, and the other open files. Call at the start of every request.",
  { file: FILE }, async ({ file }) => {
    const c = await app();
    const d = await target(c, file);
    const t = await topLevel(c, d.id);
    return ok({ file: { id: d.id, name: d.name, inFront: !!d.active, unsaved: !!d.dirty, justCreated: !!d.created },
      page: t.page, designs: t.layers, otherFiles: (await docs(c)).filter((x) => x.id !== d.id).map((x) => ({ id: x.id, name: x.name, inFront: !!x.active })),
      nextFreeSpot: freeSpot(t.layers), designSystemsApplied: [...(applied.get(d.id) || [])] });
  });

tool("open_file", "Open a design file from disk (.lumen, .fig, .sketch, .xd, .svg…) as a new tab.",
  { path: z.string() }, async ({ path }) => {
    const c = await app();
    const d = await target(c, path);
    return ok({ file: { id: d.id, name: d.name } });
  });

tool("new_file", "Open a new empty file (only when the user asks for a new file).", { name: z.string().optional() }, async ({ name }) => {
  const c = await app();
  await c.execute("file.new", name ? { name } : {});
  const d = await frontDoc(c, { create: false });
  return ok({ file: { id: d.id, name: d.name } });
});

tool("list_design_systems", "The CLIENT BRANDS' design systems for the user's design app (e.g. aptiva, fcc): id, name, colours, fonts. When the user names a brand or \"<brand> design system\", it is one of these: use it with these tools, not a Claude Design or artifact design system.", {}, async () => ok(ds.listSystems()));

tool("get_design_system_example",
  "Look at the brand's approved past designs before drawing: without a name, lists them; with names (or a word such as \"campaign\" or \"cover\"), returns up to 3 as images. Match their layout, sizes and colours; their TEXT is only an example, never copy it into a new design.",
  {
    design_system: z.string().describe("design system id, e.g. aptiva"),
    names: z.array(z.string()).optional().describe("file names from the list, or words to match (up to 3 images come back)"),
  }, async (a) => {
    const s = ds.load(a.design_system);
    const files = s.past.filter((f) => /\.(png|jpe?g)$/i.test(f));
    const base = (f) => path.basename(f);
    if (!a.names?.length) return ok({ examples: files.map(base) });
    const want = a.names.map((n) => n.toLowerCase());
    const hit = files.filter((f) => want.some((w) => base(f).toLowerCase().includes(w))).slice(0, 3);
    if (!hit.length) return ok({ error: "no example matches", examples: files.map(base) });
    return ok({ showing: hit.map(base) },
      ...hit.map((f) => ({ type: "image", data: fs.readFileSync(f).toString("base64"), mimeType: /\.png$/i.test(f) ? "image/png" : "image/jpeg" })));
  });

tool("analyze_brand",
  "Build a NEW design system from a folder of a client's past designs (jpg/png/svg/pdf, subfolders included): AI agents measure colours/fonts/sizes, sort out off-brand files, find the visual families, and write DESIGN.md, critic rules and a voice guide, installed as design system <id>. Runs in the background for several minutes; poll analyze_brand_status.",
  {
    folder: z.string().describe("absolute path of the folder with the client's designs"),
    id: z.string().optional().describe("design system id, e.g. aptiva (default: folder name)"),
    name: z.string().optional().describe("brand name, if the logo is hard to read"),
    provider: z.string().optional().describe("anthropic | openai | gemini | openrouter | groq | litellm | ollama (default: whichever API key is set, else local ollama)"),
    model: z.string().optional(),
    fresh: z.boolean().optional().describe("redo every agent step instead of resuming"),
  }, async (a) => ok(brand.start(a)));

tool("analyze_brand_status", "Progress of an analyze_brand run: state (running/done/failed), recent steps, and what to do next.",
  { id: z.string() }, async ({ id }) => ok(brand.status(id)));

tool("get_design_system",
  "Everything needed to design in a design system: tokens (colours, type, radii, spacing), components, layouts, design language and rules. Read it before the first design in that system.",
  { id: z.string().describe("design system id, e.g. fcc") }, async ({ id }) => ok(ds.brief(ds.load(id))));

tool("apply_design_system",
  "Install a design system into the file (named, else in front): colours/radii/spacing as variables, typography as text styles, brand fonts loaded. Safe to call again.",
  { id: z.string(), file: FILE }, async ({ id, file }) => {
    const c = await app();
    const d = await target(c, file);
    return ok(await applySystem(c, d.id, id));
  });

const NodeSpec = z.object({
  type: z.string().describe("frame | rectangle | ellipse | polygon | star | line | arrow | vector | text | component"),
  name: z.string().optional(),
  x: z.number().optional(), y: z.number().optional(), width: z.number().optional(), height: z.number().optional(),
  text: z.string().optional(),
  path: z.string().optional(),
  props: z.record(z.any()).optional().describe("node.set keys: fill, stroke, strokeWeight (outline width; not strokeWidth), cornerRadius, opacity, effects, layout, gap, padding, mainAlign, crossAlign, sizingH, sizingV, fontFamily, fontStyle, fontSize, lineHeight, letterSpacing, textAlignHorizontal, textStyle, clip …"),
  children: z.array(z.any()).optional().describe("child node specs (same shape), positioned relative to this one"),
}).passthrough();

tool("create_design",
  `Create a NEW design in the file (the one the user names via file, else the one in front) as one undo step: a top-level frame (the artboard) holding your layer tree. It is placed in free canvas space to the right of every existing design (or right of \`beside\`), so nothing already on the canvas is touched. Each node is {type, name, x, y, width, height, text, props, children}. Gradient fills: props.fill = {type: "linearGradient", stops: ["#0045D4", "#011F49"], angle: 180} (one layer, never stacked bands). Outlines: props.stroke = colour and props.strokeWeight = width in px (Figma's names: strokeWeight, not strokeWidth). Returns the layer ids by name and a preview.`,
  {
    name: z.string().describe("the design's (artboard's) name"),
    width: z.number(), height: z.number(),
    props: z.record(z.any()).optional().describe("artboard props, e.g. {fill: '#FFFFFF', layout: 'vertical', padding: 80 or [top, right, bottom, left], gap: 72, sizingV: 'hug', clip: true}"),
    children: z.array(NodeSpec).default([]),
    design_system: z.string().optional().describe("install this design system into the file first (if not yet)"),
    beside: z.union([z.number(), z.string()]).optional().describe("id of an existing design to place this one next to (e.g. a variant)"),
    file: FILE,
  },
  async ({ name, width, height, props, children, design_system, beside, file }) => {
    props = fixPaints(props); children = fixPaints(children);
    const c = await app();
    const d = await target(c, file, { name });
    const notes = {};
    if (design_system && !applied.get(d.id)?.has(design_system)) notes.designSystem = await applySystem(c, d.id, design_system);
    const { layers } = await topLevel(c, d.id);
    const at = freeSpot(layers, beside);
    const root = normalize({ type: "frame", name, x: at.x, y: at.y, width, height, props: { fill: "#FFFFFF", ...(props || {}) }, children });
    const res = await c.execute("command.batch", { label: `Claude: ${name}`, commands: [{ command: "node.create", params: root }] },
      { document: d.id, timeoutMs: 300_000 });
    const tree = Array.isArray(res) ? res[0] : res;
    const ids = collectIds(tree, root);
    // show the new design, but only when it is in the tab the user is looking at (never pull them away)
    if (d.active) { try { await c.execute("view.zoomSelection", {}, { document: d.id }); } catch {} }
    const img = await render(c, d.id, [tree.id], 0.5);
    copilot.session.lastDesign.set(d.id, tree.id);
    copilot.log({ tool: "create_design", file: d.name, design: tree.id, name, width, height, design_system });
    const obs = await observe(c, d, tree.id, design_system, { nudges: true });
    return ok({ file: d.name, design: tree.id, placedAt: at, layerIds: ids, ...notes, ...obs }, ...(img ? [img] : []));
  });

tool("edit_design",
  `Change existing layers as ONE undo step (all or nothing). commands: [{command, params}] engine commands, e.g.
node.set {ids, props:{fill, stroke, strokeWeight, cornerRadius, fontSize, layout, gap, …}} · text.set {id, text} · node.create {type, parent, …} · edit.delete {ids} · node.reparent {ids, parent, index?} · edit.duplicate {ids} · transform.move {ids, dx, dy} · fill.set {ids, index: 0, paint}.
Gradients: paint {type: "linearGradient", stops: ["#0045D4", "#011F49"], angle: 180} (CSS angle; 180 = top to bottom).
A step may be named with "as" and referenced later with {"$ref": name}. Use list_commands to find others.`,
  { commands: z.array(z.object({ command: z.string(), params: z.record(z.any()).optional(), as: z.string().optional() }).passthrough()),
    label: z.string().describe("the undo step's name, e.g. 'Bigger title'"), file: FILE },
  async ({ commands, label, file }) => {
    const c = await app();
    const d = await target(c, file, { create: false });
    const r = await c.execute("command.batch", { label: `Claude: ${label}`, commands: fixPaints(commands) }, { document: d.id, timeoutMs: 300_000 });
    copilot.log({ tool: "edit_design", file: d.name, label, commands: commands.map((x) => x.command) });
    const last = copilot.session.lastDesign.get(d.id);
    const obs = last != null ? await observe(c, d, last) : {};
    return ok({ file: d.name, results: r, ...obs });
  });

// ── design copilot: script agents (no LLM) that plan, fetch/grade assets and observe ────────────────

/** The design system a file uses: the one named, else the last one applied to it this session. */
function dsFor(d, explicit) {
  if (explicit) return explicit;
  const s = applied.get(d.id);
  return s && s.size ? [...s].pop() : null;
}

/** The observer's pass over one design (plus process nudges); never fails the tool it is attached to. */
async function observe(c, d, designId, explicitDs, { nudges = false } = {}) {
  const out = {};
  const dsId = dsFor(d, explicitDs);
  if (nudges) {
    const hints = [];
    if (!dsId && ds.listSystems().length) hints.push(`No design system is applied to this file. For client work pass design_system (have: ${ds.listSystems().map((x) => x.id).join(", ")}).`);
    if (dsId && !copilot.session.planned.has(dsId) && !copilot.session.nudged.has(`plan:${dsId}`)) {
      copilot.session.nudged.add(`plan:${dsId}`);
      hints.push(`Tip: plan_design {brief, design_system: "${dsId}"} gives the brand's canvas, family, styles, safe area, checklist and image/icon queries before drawing.`);
    }
    if (hints.length) out.copilot_hints = hints;
  }
  if (!dsId) return out;
  try {
    const tree = await c.request("node.get", { document: d.id, id: designId, depth: 10 });
    const r = await copilot.call("review", { tree, design_system: dsId, copy: copilot.session.copy.get(dsId) });
    copilot.log({ observer: r.verdict, score: r.score, design: designId, rules: r.findings.map((f) => f.rule) });
    Object.assign(out, copilot.digest(r));
  } catch (e) { out.observer = `could not review: ${e.message}`; }
  return out;
}

tool("plan_design",
  "Before drawing for a brand: the design copilot (scripts, no AI) turns the brief + design system into a plan: canvas size for the format, the visual family to use and its guide, text styles, colours, safe area, logo spot, slide count, the brand's checklist, and image/icon search terms.",
  { brief: z.string().describe("what the user asked for, verbatim"), design_system: z.string(), slides: z.number().int().optional(),
    copy: z.string().optional().describe("the approved text for the design, verbatim (every word the user wants on it). Default: the brief") },
  async ({ brief, design_system, slides, copy }) => {
    const p = await copilot.call("plan", { brief, design_system, slides });
    copilot.session.planned.add(design_system);
    copilot.session.copy.set(design_system, copy || brief);
    p.content_rule = "Use ONLY the approved copy, word for word. Add no text of your own (no eyebrows, labels, taglines or numbers that were not given). The observer checks every text layer against it.";
    copilot.log({ tool: "plan_design", design_system, brief: brief.slice(0, 200), format: p.format, family: p.family });
    p.next = `Now decide which photos and icons this design needs (image_queries / icon_queries above are only keyword guesses) and fetch them all in ONE fetch_assets {design_system: "${design_system}", images: [{name, query, orientation, use, background}], icons: [{name, query, use}]}. Then draw, placing them with place_image / place_icon {ref}, and place_logo.`;
    return ok(p);
  });

const nameOk = (n) => String(n).replace(/[^A-Za-z0-9_-]+/g, "-").slice(0, 40) || "asset";

tool("fetch_assets",
  `Step 1 of brand design, before drawing: YOU decide which photos and icons the design needs, and the asset agents (scripts, no AI) fetch them all at once.
- images: each need is searched on free photo sources (Pexels/Unsplash/Pixabay when keys are set, Openverse, Wikimedia). The agents pick the best fit for the brand, download it, and preview it colour-graded the way it will look (dark background = mono, light = wash).
- icons: matched in the brand's icon style and recoloured to the brand.
Returns refs (your names; alternatives are name.2, name.3) and a contact sheet image to look at. Use short concrete queries ("bank meeting", "data center"); a long query is shortened automatically.`,
  { design_system: z.string(),
    images: z.array(z.object({ name: z.string().describe("your id, e.g. hero"), query: z.string(), use: z.string().optional().describe("where it goes / what it is for"),
      orientation: z.enum(["landscape", "portrait", "square"]).optional(), background: z.string().optional().describe("hex the photo sits on (decides the grade)"),
      family: z.string().optional(), kind: z.enum(["photo", "illustration"]).optional(),
      grade: z.enum(["mono", "wash", "duotone", "multiply", "none"]).optional() })).optional(),
    icons: z.array(z.object({ name: z.string(), query: z.string().describe("a simple noun: shield, chart, bank"), use: z.string().optional(),
      style: z.enum(["line", "filled", "duotone"]).optional(), color: z.string().optional() })).optional() },
  async ({ design_system, images = [], icons = [] }) => {
    if (!images.length && !icons.length) throw new Error("say what you need: images and/or icons");
    const r = await copilot.call("fetch_assets", { design_system, images: images.map((x) => ({ ...x, name: nameOk(x.name) })),
      icons: icons.map((x) => ({ ...x, name: nameOk(x.name) })) }, { timeoutMs: 240_000 });
    copilot.session.fetched.add(design_system);
    const imgs = r.images.map((x) => {
      if (x.error) return { name: x.name, error: x.error };
      copilot.session.images.set(x.name, { ...x.chosen, path: x.path, credit: x.chosen && { source: x.chosen.source, title: x.chosen.title, author: x.chosen.author, license: x.chosen.license, page_url: x.chosen.page_url }, background: images.find((n) => nameOk(n.name) === x.name)?.background, grade: x.grade.mode });
      x.alternatives.forEach((a, i) => copilot.session.images.set(`${x.name}.${i + 2}`, a));
      return { ref: x.name, use: x.use, found: x.chosen.title.slice(0, 70), size: `${x.chosen.width}x${x.chosen.height}`, license: x.chosen.license,
        grade: x.grade.mode, alternatives: x.alternatives.map((a, i) => `${x.name}.${i + 2}`) };
    });
    const icos = r.icons.map((x) => {
      if (x.error) return { name: x.name, error: x.error };
      copilot.session.icons.set(x.name, x.icon);
      x.alternatives.forEach((a, i) => copilot.session.icons.set(`${x.name}.${i + 2}`, a));
      return { ref: x.name, icon: x.icon, color: x.color, alternatives: x.alternatives.map((a, i) => `${x.name}.${i + 2} (${a})`) };
    });
    copilot.log({ tool: "fetch_assets", design_system, images: imgs.map((x) => x.ref || `${x.name}: missing`), icons: icos.map((x) => x.ref ? `${x.ref}=${x.icon}` : `${x.name}: missing`), seconds: r.seconds });
    const parts = [{ images: imgs, icons: icos, seconds: r.seconds,
      next: "Look at the sheet. Place with place_image {ref, x, y, width, height, parent} (graded on the canvas automatically) and place_icon {ref, x, y, size, parent}. Swap a weak pick by using its alternative ref. Missing ones: fetch again with a simpler query." }];
    if (r.sheet && fs.existsSync(r.sheet)) parts.push({ type: "image", data: fs.readFileSync(r.sheet).toString("base64"), mimeType: "image/jpeg" });
    return ok(...parts);
  });

tool("place_logo",
  "Put the brand's logo (vector, editable) into a design at the brand's logo position and size. The variant (for light or dark backgrounds) follows the background.",
  { parent: z.union([z.number(), z.string()]).describe("the design (artboard) id"), background: z.string().optional().describe("hex behind the logo"),
    x: z.number().optional(), y: z.number().optional(), height: z.number().optional().describe("px; default the brand's logo height"),
    design_system: z.string().optional(), file: FILE },
  async (a) => {
    const c = await app();
    const d = await target(c, a.file, { create: false });
    const dsId = dsFor(d, a.design_system);
    if (!dsId) throw new Error("which design system? pass design_system");
    const lg = await copilot.call("logo", { design_system: dsId, background: a.background });
    const frame = await c.request("node.get", { document: d.id, id: a.parent, depth: 0 });
    const fw = frame?.width || frame?.absoluteBounds?.width || 1080;
    const brandH = lg.height || Math.round(fw * 0.032);
    const h = a.height || Math.round(brandH * (fw / 1080));
    const info = await copilot.call("brand", { design_system: dsId });
    const m = Math.round((info.margin || 54) * (fw / 1080));
    const commands = [{ command: "file.import", as: "logo", params: { path: lg.path, x: 0, y: 0 } },
      { command: "node.reparent", params: { ids: [{ $ref: "logo" }], parent: a.parent } }];
    const r = await c.execute("command.batch", { label: "Copilot: logo", commands }, { document: d.id });
    const id = (Array.isArray(r) ? r[0] : r)?.id;
    const node = await c.request("node.get", { document: d.id, id, depth: 0 });
    const w0 = node?.width || 1, h0 = node?.height || 1;
    const w = Math.round(w0 * (h / h0));
    const pos = lg.position || "top-left";
    const x = a.x ?? (pos.includes("right") ? fw - m - w : pos.includes("center") ? Math.round((fw - w) / 2) : m);
    const fh = frame?.height || frame?.absoluteBounds?.height || fw;
    const y = a.y ?? (pos.includes("bottom") ? fh - m - h : m);
    await c.execute("command.batch", { label: "Copilot: logo position", commands: [{ command: "node.set", params: { ids: [id], props: { x, y, width: w, height: h, name: "Logo" } } }] }, { document: d.id });
    copilot.log({ tool: "place_logo", design_system: dsId, variant: lg.variant });
    return ok({ id, variant: lg.variant, x, y, width: w, height: h });
  });

tool("find_images",
  "Search free photo sources for a design (Openverse/Wikimedia without keys; Pexels/Unsplash/Pixabay when their free keys are set). With design_system, results are ranked by how well their colours already fit the brand. Returns refs to pass to place_image.",
  { query: z.string(), orientation: z.enum(["landscape", "portrait", "square"]).optional(), n: z.number().int().min(1).max(20).optional(),
    design_system: z.string().optional(), kind: z.enum(["photo", "illustration"]).optional() },
  async ({ query, orientation, n, design_system, kind }) => {
    const r = await copilot.call("find_images", { query, orientation, n: n ?? 8, design_system, kind: kind ?? "photo" }, { timeoutMs: 90_000 });
    const list = r.results.map((x) => {
      const ref = `img${copilot.session.images.size + 1}`;
      copilot.session.images.set(ref, x);
      return { ref, title: x.title.slice(0, 80), size: `${x.width}x${x.height}`, source: x.source, license: x.license, brand_fit: x.brand_fit, thumb: x.thumb };
    });
    return ok({ query, sources: r.sources, ...(Object.keys(r.errors).length ? { errors: r.errors } : {}), results: list,
      note: "Look at thumbs if unsure; place_image {ref} downloads, colour-grades to the brand and places it." });
  });

tool("place_image",
  `Put a photo into a design, colour-graded to the brand the way designers do it in Figma: a layer filled with the brand colour with the photo on top (blend mode + adjustments), so it stays editable. grade: auto (picks by the background) | mono | wash | duotone | multiply | gradient (baked into the file) | none.`,
  { ref: z.string().optional().describe("a fetch_assets ref (e.g. hero, hero.2) or a find_images ref (img3)"), path: z.string().optional().describe("or a local image file"),
    parent: z.union([z.number(), z.string()]).optional().describe("frame to put it in (e.g. the design id)"),
    x: z.number(), y: z.number(), width: z.number(), height: z.number(), name: z.string().optional(),
    grade: z.enum(["auto", "mono", "wash", "duotone", "multiply", "gradient", "none"]).optional(),
    background: z.string().optional().describe("hex of what is around the photo (helps auto)"), family: z.string().optional(),
    cornerRadius: z.number().optional(), design_system: z.string().optional(), file: FILE },
  async (a) => {
    const c = await app();
    const d = await target(c, a.file, { create: false });
    let src = a.path, credit = null;
    if (a.ref) {
      const hit = copilot.session.images.get(a.ref);
      if (!hit) throw new Error(`no image ${a.ref}; run fetch_assets (or find_images) first`);
      if (hit.path) { src = hit.path; credit = hit.credit; a.background ??= hit.background; if (hit.grade && !a.grade) a.grade = hit.grade; }
      else { const got = await copilot.call("get_image", { result: hit }, { timeoutMs: 120_000 }); src = got.path; credit = got.credit; }
    }
    if (!src) throw new Error("pass ref (from find_images) or path");
    const dsId = dsFor(d, a.design_system);
    const mode = a.grade ?? (dsId ? "auto" : "none");
    const name = a.name || "Photo";
    const base = { x: a.x, y: a.y, width: a.width, height: a.height, ...(a.parent != null ? { parent: a.parent } : {}) };
    const radius = a.cornerRadius != null ? { cornerRadius: a.cornerRadius } : {};
    let commands, how;
    if (mode === "none" || !dsId) {
      commands = [{ command: "node.create", as: "box", params: { type: "rectangle", name, ...base, props: { ...radius } } },
        { command: "image.place", params: { path: src, target: { $ref: "box" }, mode: "fill" } }];
      how = "placed without grading";
    } else if (mode === "gradient") {
      const g = await copilot.call("grade_image", { path: src, design_system: dsId, mode: "gradient", background: a.background, family: a.family });
      commands = [{ command: "node.create", as: "box", params: { type: "rectangle", name: `${name} · graded (gradient map)`, ...base, props: { ...radius } } },
        { command: "image.place", params: { path: g.path, target: { $ref: "box" }, mode: "fill" } }];
      how = `baked gradient map ${g.recipe.stops.join(" → ")}`;
    } else {
      const g = await copilot.call("editable_grade", { layer_id: "__BOX__", design_system: dsId, mode: mode === "auto" ? null : mode, background: a.background, family: a.family });
      const grade = JSON.parse(JSON.stringify(g.commands).replaceAll('"__BOX__"', '{"$ref":"box"}'));
      commands = [{ command: "node.create", as: "box", params: { type: "rectangle", name: `${name} · graded (${g.recipe.mode} ${g.base_color})`, ...base, props: { fill: g.base_color, ...radius } } },
        { command: "image.place", params: { path: src, target: { $ref: "box" }, mode: "fill" } }, ...grade];
      how = `editable ${g.recipe.mode}: brand colour ${g.base_color} under the photo, blend ${g.recipe.blend} at ${Math.round(g.recipe.opacity * 100)}%, adjustments ${JSON.stringify(g.recipe.filters)}`;
    }
    const r = await c.execute("command.batch", { label: `Copilot: ${name}`, commands }, { document: d.id, timeoutMs: 180_000 });
    copilot.log({ tool: "place_image", file: d.name, src, grade: mode, how });
    const id = (Array.isArray(r) ? r[0] : r)?.id;
    return ok({ id, grade: how, ...(credit ? { credit: credit.license, attribution: `${credit.title} - ${credit.author} (${credit.license}) ${credit.page_url || ""}`.trim() } : {}) });
  });

tool("find_icons",
  "Search open-source icons (Iconify: Lucide, Tabler, Phosphor, Material… no key). With design_system the brand's icon style (line/filled/duotone) is used. Returns icon names for place_icon.",
  { query: z.string(), style: z.enum(["line", "filled", "duotone"]).optional(), n: z.number().int().min(1).max(30).optional(), design_system: z.string().optional() },
  async ({ query, style, n, design_system }) => ok(await copilot.call("find_icons", { query, style, n: n ?? 12, design_system }, { timeoutMs: 60_000 })));

tool("place_icon",
  "Put an icon into a design as an editable vector, in the brand's icon colour and stroke weight (or the colour given).",
  { ref: z.string().optional().describe("a fetch_assets icon ref, e.g. validate or validate.2"),
    icon: z.string().optional().describe("or prefix:name from find_icons, e.g. lucide:chart-line"), parent: z.union([z.number(), z.string()]).optional(),
    x: z.number(), y: z.number(), size: z.number().default(64), color: z.string().optional(), design_system: z.string().optional(), file: FILE },
  async ({ ref, icon, parent, x, y, size, color, design_system, file }) => {
    if (ref) { icon = copilot.session.icons.get(ref); if (!icon) throw new Error(`no icon ${ref}; run fetch_assets first`); }
    if (!icon) throw new Error("pass ref (from fetch_assets) or icon");
    const c = await app();
    const d = await target(c, file, { create: false });
    const svg = await copilot.call("get_icon", { icon, color, size: Math.round(size), design_system: dsFor(d, design_system) }, { timeoutMs: 60_000 });
    const commands = [{ command: "file.import", as: "icon", params: { path: svg.path, x, y } }];
    if (parent != null) commands.push({ command: "node.reparent", params: { ids: [{ $ref: "icon" }], parent } });
    commands.push({ command: "node.set", params: { ids: [{ $ref: "icon" }], props: { x, y, width: size, height: size, name: `Icon ${icon}` } } });
    const r = await c.execute("command.batch", { label: `Copilot: icon ${icon}`, commands }, { document: d.id });
    copilot.log({ tool: "place_icon", icon, color: svg.color });
    return ok({ id: (Array.isArray(r) ? r[0] : r)?.id, icon, color: svg.color, license: svg.license });
  });

tool("review_design",
  "The observer: checks a design against the brand (format, palette, fonts, type scale, contrast, margins, cut-off layers, logo, casing, placeholder text, ungraded photos) and returns fixes as engine commands. fix: true applies them in one undo step and re-checks.",
  { id: z.union([z.number(), z.string()]).describe("the design (artboard) id"), design_system: z.string().optional(), fix: z.boolean().optional(),
    copy: z.string().optional().describe("the approved text, verbatim (default: the copy given to plan_design)"), file: FILE },
  async ({ id, design_system, fix, copy, file }) => {
    const c = await app();
    const d = await target(c, file, { create: false });
    const dsId = dsFor(d, design_system);
    if (!dsId) throw new Error("which design system? pass design_system (or apply one to the file first)");
    const tree = await c.request("node.get", { document: d.id, id, depth: 10 });
    const approved = copy || copilot.session.copy.get(dsId);
    const before = await copilot.call("review", { tree, design_system: dsId, copy: approved });
    if (!fix || !before.fix_commands.length) return ok(copilot.digest(before, 30));
    await c.execute("command.batch", { label: "Copilot: brand fixes", commands: before.fix_commands, onError: "continue" }, { document: d.id });
    const after = await copilot.call("review", { tree: await c.request("node.get", { document: d.id, id, depth: 10 }), design_system: dsId, copy: approved });
    copilot.log({ tool: "review_design", fixed: before.fix_commands.length, before: before.score, after: after.score });
    const img = await render(c, d.id, [Number(id) || id], 0.5);
    return ok({ applied: before.fix_commands.length, score: `${before.score} → ${after.score}`, ...copilot.digest(after, 30) }, ...(img ? [img] : []));
  });

tool("inspect",
  "Layer tree of the file (named, else in front) as an outline, or one layer with its properties when id is given.",
  { id: z.union([z.number(), z.string()]).optional(), depth: z.number().int().min(1).max(12).optional(), file: FILE },
  async ({ id, depth, file }) => {
    const c = await app();
    const d = await target(c, file, { create: false });
    if (id != null) return ok(await c.request("node.get", { document: d.id, id, depth: depth ?? 3 }));
    return ok(await c.request("document.inspect", { document: d.id, depth: depth ?? 4, outline: true }));
  });

tool("preview", "PNG of a design (or layers) as the app renders it. Look at it before telling the user it is done.",
  { ids: z.array(z.union([z.number(), z.string()])).optional().describe("default: every design on the page"), scale: z.number().min(0.05).max(2).optional(), file: FILE },
  async ({ ids, scale, file }) => {
    const c = await app();
    const d = await target(c, file, { create: false });
    const want = ids?.length ? ids : (await topLevel(c, d.id)).layers.map((l) => l.id);
    if (!want.length) return ok("the page is empty");
    return ok(await render(c, d.id, want, scale ?? 0.5));
  });

tool("run_command", "Run any single app command (escape hatch). Its own undo step.",
  { command: z.string(), params: z.record(z.any()).optional(), file: FILE }, async ({ command, params, file }) => {
    const c = await app();
    const d = await target(c, file, { create: false });
    const pr = fixPaints(params || {});
    if (/^(fill|stroke)\.set$/.test(command) && !pr.paint && !pr.color && (pr.angle != null || pr.gradientTransform || pr.stops))
      throw new Error(`${command} needs the whole paint, not just its angle/stops: {ids, index, paint: {type: "linearGradient", stops: [...], angle}}`);
    return ok(await c.execute(command, pr, { document: d.id }));
  });

tool("list_commands", "App commands with their parameters; filter by a word (e.g. 'text', 'layout', 'style').",
  { filter: z.string().optional() }, async ({ filter }) => {
    const c = await app();
    const all = await c.request("engine.commands", {});
    const f = filter?.toLowerCase();
    const hits = (all || []).filter((x) => !f || x.id.toLowerCase().includes(f) || (x.label || "").toLowerCase().includes(f));
    return ok(hits.slice(0, 80).map((x) => ({ id: x.id, params: x.params })));
  });

tool("undo", "Undo the last change in the file (named, else in front).", { file: FILE }, async ({ file }) => {
  const c = await app();
  const d = await target(c, file, { create: false });
  return ok(await c.execute("edit.undo", {}, { document: d.id }));
});

tool("save_file", "Save the file in front (a path is needed the first time, e.g. D:/designs/fcc.lumen).",
  { path: z.string().optional(), file: FILE }, async ({ path, file }) => {
    const c = await app();
    const d = await target(c, file, { create: false });
    return ok(await c.execute("file.save", path ? { path } : {}, { document: d.id }));
  });

registerTools();
await server.connect(new StdioServerTransport());
