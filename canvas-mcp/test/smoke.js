// End-to-end check over stdio, as Claude Desktop talks to the server.
//   node test/smoke.js          → handshake, tools, design systems (no app needed)
//   node test/smoke.js --app    → also drives the app: current file, FCC install, two designs side by side
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const withApp = process.argv.includes("--app");
const client = new Client({ name: "smoke", version: "0" });
await client.connect(new StdioClientTransport({ command: process.execPath, args: [path.join(ROOT, "src", "server.js")] }));

// Single-tool mode (the default): every tool is an action of "design"; call it the same way.
{
  const names = (await client.listTools()).tools.map((t) => t.name);
  if (names.length === 1 && names[0] === "design") {
    const orig = client.callTool.bind(client);
    client.callTool = (p, ...rest) => orig({ name: "design", arguments: { action: p.name, args: p.arguments } }, ...rest);
  }
}

const call = async (name, args = {}) => {
  const r = await client.callTool({ name, arguments: args });
  const txt = r.content.filter((c) => c.type === "text").map((c) => c.text).join("\n");
  const imgs = r.content.filter((c) => c.type === "image");
  console.log(`\n▶ ${name} ${r.isError ? "FAILED" : "ok"}${imgs.length ? ` (+${imgs.length} image)` : ""}\n${txt.slice(0, 1200)}`);
  if (r.isError) process.exitCode = 1;
  imgs.forEach((im, i) => fs.writeFileSync(path.join(ROOT, "test", `out-${name}-${i}.png`), Buffer.from(im.data, "base64")));
  return { r, txt, json: (() => { try { return JSON.parse(txt); } catch { return null; } })() };
};

const tools = await client.listTools();
console.log("tools:", tools.tools.map((t) => t.name).join(", "));
await call("list_design_systems");
const brief = await call("get_design_system", { id: "fcc" });
if (!brief.txt.includes("#0164F0")) { console.log("brief is missing FCC primary"); process.exitCode = 1; }

if (withApp) {
  await call("status");
  await call("current_file");
  await call("apply_design_system", { id: "fcc" });
  const header = (title) => ({
    type: "frame", name: "header-bar", width: 1920, height: 118,
    props: { fill: { $var: "FCC Colors/header-bar" }, layout: "horizontal", mainAlign: "center", crossAlign: "center", sizingH: "fill" },
    children: [{ type: "text", name: "title", text: title, props: { textStyle: "FCC/title", textFills: "#0164F0" } }],
  });
  const card = (n, head, body) => ({
    type: "frame", name: `card-${n}`, width: 1500,
    props: { fill: "#E6F0FE", cornerRadius: 20, layout: "horizontal", padding: 40, gap: 36, crossAlign: "center", sizingV: "hug" },
    children: [
      { type: "ellipse", name: `marker-${n}`, width: 88, height: 88, props: { fill: "#FFFFFF", stroke: "#4E93F5", strokeWeight: 3 } },
      { type: "frame", name: `text-${n}`, width: 1200, props: { fill: "none", layout: "vertical", gap: 8, sizingH: "fill", sizingV: "hug" },
        children: [
          { type: "text", name: `heading-${n}`, text: head, props: { textStyle: "FCC/heading", textFills: "#383838" } },
          { type: "text", name: `body-${n}`, text: body, props: { textStyle: "FCC/body", textFills: "#383838" } },
        ] },
    ],
  });
  const design = (name, title) => ({
    name, width: 1920, height: 1080, design_system: "fcc",
    props: { fill: "#FFFFFF", layout: "vertical", crossAlign: "center", gap: 48, padding: { top: 0, bottom: 80, left: 0, right: 0 }, sizingV: "hug" },
    children: [header(title),
      card(1, "Know your margin floor", "Price never goes below cost plus the margin you need."),
      card(2, "Watch competitor moves", "Track the five rivals that set your category's price."),
      card(3, "Test before you roll out", "Try a new price in one region for two weeks first.")],
  });
  const a = await call("create_design", design("Pricing tips v1", "Three pricing habits that protect your margin"));
  const b = await call("create_design", { ...design("Pricing tips v2", "Protect your margin: three habits"), beside: a.json?.design });
  const cur = await call("current_file");
  const ds = cur.json?.designs || [];
  const [d1, d2] = [ds.find((d) => d.id === a.json?.design), ds.find((d) => d.id === b.json?.design)];
  if (!d1 || !d2) { console.log("✗ designs not both on the canvas"); process.exitCode = 1; }
  else if (d2.x < d1.x + d1.width) { console.log("✗ second design overlaps the first"); process.exitCode = 1; }
  else console.log(`✓ two designs side by side: #${d1.id} at x=${d1.x}, #${d2.id} at x=${d2.x}`);
  await call("edit_design", { label: "Bigger title", commands: [{ command: "node.set", params: { ids: [b.json?.layerIds?.title], props: { fontSize: 56 } } }] });
}
await client.close();
console.log(process.exitCode ? "\nSMOKE: FAILED" : "\nSMOKE: PASSED");
