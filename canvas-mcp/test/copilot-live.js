// Live test of the design copilot through the MCP, against the running app (started if needed):
// plan -> create a deliberately off-brand design -> observer findings -> review_design fix -> photo graded
// the Figma way -> icon in brand colour.     node test/copilot-live.js [photo.jpg]
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const photo = process.argv[2];
const client = new Client({ name: "copilot-live", version: "0" });
await client.connect(new StdioClientTransport({ command: process.execPath, args: [path.join(ROOT, "src", "server.js")] }));

// Single-tool mode (the default): every tool is an action of "design"; call it the same way.
{
  const names = (await client.listTools()).tools.map((t) => t.name);
  if (names.length === 1 && names[0] === "design") {
    const orig = client.callTool.bind(client);
    client.callTool = (p, ...rest) => orig({ name: "design", arguments: { action: p.name, args: p.arguments } }, ...rest);
  }
}
let failed = 0;
const check = (cond, msg) => { console.log((cond ? "ok   " : "FAIL ") + msg); if (!cond) failed++; };
async function call(name, args) {
  const r = await client.callTool({ name, arguments: args });
  const text = r.content.filter((c) => c.type === "text").map((c) => c.text).join("\n");
  const imgs = r.content.filter((c) => c.type === "image");
  if (r.isError) throw new Error(`${name}: ${text}`);
  let data; try { data = JSON.parse(text); } catch { data = text; }
  return { data, imgs };
}

const plan = (await call("plan_design", { brief: "Instagram post: AI is changing credit risk", design_system: "fcc" })).data;
check(plan.canvas && plan.checklist?.length, `plan: canvas ${JSON.stringify(plan.canvas)}, family ${plan.family}, ${plan.checklist.length} checklist items`);

await call("new_file", { name: "copilot live test" });
const made = (await call("create_design", {
  name: "Off-brand post", width: 1080, height: 1080, design_system: "fcc", props: { fill: "#FFFFFF" },
  children: [
    { type: "text", name: "Title", x: 20, y: 80, width: 900, text: "AI IS CHANGING CREDIT RISK", props: { fontFamily: "Arial", fontSize: 61, fill: "#FF00FF" } },
    { type: "text", name: "Body", x: 80, y: 200, width: 800, text: "Governance decides who does it well", props: { fontFamily: "Inter", fontSize: 30, fill: "#DDDDDD" } },
  ],
})).data;
check(made.observer && made.findings?.length, `observer after create_design: ${made.observer}; ${made.findings?.length} findings`);
for (const f of made.findings || []) console.log("      " + f);

const fixed = await call("review_design", { id: made.design, fix: true });
check(/→/.test(fixed.data.score) && Number(fixed.data.score.split("→")[1]) > Number(fixed.data.score.split("→")[0]), `review_design fix: score ${fixed.data.score}, ${fixed.data.applied} fixes applied`);
if (fixed.imgs[0]) fs.writeFileSync(path.join(ROOT, "..", "design-copilot", "cache", "live-fixed.png"), Buffer.from(fixed.imgs[0].data, "base64"));

if (photo) {
  const placed = (await call("place_image", { path: photo, parent: made.design, x: 80, y: 420, width: 920, height: 560, grade: "auto", background: "#0B1F4B", cornerRadius: 20, name: "Hero photo" })).data;
  check(placed.id && /editable/.test(placed.grade), `place_image graded: ${placed.grade}`);
}
const icons = (await call("find_icons", { query: "shield", design_system: "fcc" })).data;
check(icons.icons?.length, `find_icons: ${icons.icons.slice(0, 3).map((i) => i.icon).join(", ")}`);
const icon = (await call("place_icon", { icon: icons.icons[0].icon, parent: made.design, x: 920, y: 80, size: 80 })).data;
check(icon.id != null && icon.color === "#4E93F5", `place_icon: id ${icon.id}, colour ${icon.color}`);

const final = await call("preview", { ids: [made.design], scale: 0.5 });
if (final.imgs[0]) fs.writeFileSync(path.join(ROOT, "..", "design-copilot", "cache", "live-final.png"), Buffer.from(final.imgs[0].data, "base64"));
const after = (await call("review_design", { id: made.design })).data;
console.log("final observer:", after.observer); for (const f of after.findings || []) console.log("      " + f);
console.log(failed ? `FAILED ${failed}` : "ALL PASSED");
await client.close();
process.exit(failed ? 1 : 0);
