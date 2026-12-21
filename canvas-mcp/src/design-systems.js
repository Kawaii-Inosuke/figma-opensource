// Design systems live in ../design-systems/<id>/ : DESIGN.md (YAML front matter = tokens, body = the
// design language), critic_rules.md (what every design is checked against), assets/fonts, past/ (approved work).
import fs from "node:fs";
import path from "node:path";
import YAML from "yaml";
import { ROOT } from "./app.js";

export const DS_DIR = path.join(ROOT, "design-systems");

export function listSystems() {
  if (!fs.existsSync(DS_DIR)) return [];
  return fs.readdirSync(DS_DIR, { withFileTypes: true })
    .filter((d) => d.isDirectory() && fs.existsSync(path.join(DS_DIR, d.name, "DESIGN.md")))
    .map((d) => {
      const s = load(d.name);
      return { id: s.id, name: s.name, description: s.meta.description, colors: s.meta.colors, fonts: s.fonts(),
        pastDesigns: s.past.length };
    });
}

export function load(id) {
  if (!/^[a-z0-9][a-z0-9_-]*$/i.test(id)) throw new Error(`bad design system id ${JSON.stringify(id)}`);
  const dir = path.join(DS_DIR, id);
  const file = path.join(dir, "DESIGN.md");
  if (!fs.existsSync(file)) throw new Error(`no design system "${id}" (have: ${fs.existsSync(DS_DIR) ? fs.readdirSync(DS_DIR).join(", ") : "none"})`);
  const text = fs.readFileSync(file, "utf8");
  const m = text.match(/^---\r?\n([\s\S]*?)\r?\n---\r?\n?([\s\S]*)$/);
  const meta = m ? YAML.parse(m[1]) : {};
  const body = m ? m[2] : text;
  const read = (p) => (fs.existsSync(p) ? fs.readFileSync(p, "utf8") : "");
  const listFiles = (sub, re) => {
    const d = path.join(dir, sub);
    return fs.existsSync(d) ? fs.readdirSync(d).filter((f) => re.test(f)).map((f) => path.join(d, f)) : [];
  };
  return {
    id, dir, meta, body,
    name: meta.name || id,
    rules: read(path.join(dir, "critic_rules.md")),
    fontFiles: listFiles(path.join("assets", "fonts"), /\.(ttf|otf|woff2?)$/i),
    past: listFiles("past", /\.(svg|png|jpe?g)$/i),
    fonts() { return [...new Set(Object.values(meta.typography || {}).map((t) => t.fontFamily).filter(Boolean))]; },
  };
}

const WEIGHT = { 100: "Thin", 200: "ExtraLight", 300: "Light", 400: "Regular", 500: "Medium", 600: "SemiBold", 700: "Bold", 800: "ExtraBold", 900: "Black" };
const px = (v) => (typeof v === "number" ? v : parseFloat(String(v)));

/** DTCG tokens: one collection per token group, named "<System> / <group>". */
export function dtcgTokens(s) {
  const prefix = s.meta.name ? shortName(s) : s.id.toUpperCase();
  const out = {};
  const colors = s.meta.colors || {};
  if (Object.keys(colors).length) {
    out[`${prefix} Colors`] = Object.fromEntries(Object.entries(colors).map(([k, v]) => [k, { $type: "color", $value: normHex(v) }]));
  }
  for (const [group, type] of [["rounded", "dimension"], ["spacing", "dimension"]]) {
    const g = s.meta[group];
    if (g && Object.keys(g).length) {
      out[`${prefix} ${group === "rounded" ? "Radius" : "Spacing"}`] = Object.fromEntries(
        Object.entries(g).map(([k, v]) => [k, { $type: type, $value: `${px(v)}px` }]));
    }
  }
  return out;
}

/** Text styles as style.create values (node.set spellings). */
export function textStyles(s) {
  return Object.entries(s.meta.typography || {}).map(([k, t]) => ({
    name: `${shortName(s)}/${k}`,
    value: {
      fontFamily: t.fontFamily,
      fontStyle: WEIGHT[t.fontWeight] || "Regular",
      fontSize: px(t.fontSize),
      ...(t.lineHeight ? { lineHeight: typeof t.lineHeight === "number" && t.lineHeight < 4 ? `${Math.round(t.lineHeight * 100)}%` : t.lineHeight } : {}),
    },
  }));
}

export function shortName(s) {
  const m = String(s.meta.name || s.id).match(/\(([^)]+)\)/);
  return m ? m[1] : s.meta.name || s.id.toUpperCase();
}

/** #RRGGBBAA hex stays; #RGB expands. */
function normHex(v) {
  const h = String(v).trim();
  if (/^#[0-9a-f]{3}$/i.test(h)) return "#" + [...h.slice(1)].map((c) => c + c).join("");
  return h.toUpperCase();
}

/** The brief Claude reads before designing in this system. */
export function brief(s) {
  const t = s.meta;
  const tokens = YAML.stringify({ colors: t.colors, typography: t.typography, rounded: t.rounded, spacing: t.spacing, components: t.components,
    canvas: t.canvas || t.infographic?.canvas, formats: t.formats, logo: t.logo, families: t.families,
    content_max_width: t.infographic?.content_max_width, layouts: t.infographic?.layouts });
  const voice = fs.existsSync(path.join(s.dir, "VOICE.md")) ? fs.readFileSync(path.join(s.dir, "VOICE.md"), "utf8") : "";
  return [
    `# ${s.name} (design system id \`${s.id}\`)`,
    t.description || "",
    "## Tokens\n```yaml\n" + tokens + "```",
    "## Design language\n" + s.body.trim(),
    s.rules ? "## Rules every design is checked against\n" + s.rules.trim() : "",
    voice ? "## Copy\n" + voice.replace(/^# .*\n/, "").trim() : "",
    `## In the file\nAfter apply_design_system, colours are variables (collection "${shortName(s)} Colors": bind with {"$var": "${shortName(s)} Colors/primary"} in fill/stroke) and text styles are "${shortName(s)}/<name>" (textStyle prop). Plain hex values from the tokens are fine too.`,
    s.past.length ? `## Approved past work\n${s.past.length} files; call get_design_system_example to look at one.` : "",
  ].filter(Boolean).join("\n\n");
}
