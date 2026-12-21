// Live test of the asset step for a brand (Aptiva by default), against the running app:
// plan_design -> fetch_assets (LLM-decided needs; sheet comes back) -> apply_design_system -> create_design ->
// place_image / place_icon by ref -> place_logo -> preview + observer.      node test/assets-live.js [design_system]
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const DS = process.argv[2] || "aptiva";
const OUT = path.join(ROOT, "..", "design-copilot", "cache");
const client = new Client({ name: "assets-live", version: "0" });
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

const plan = (await call("plan_design", { brief: "Carousel cover: One credit model, five checkpoints. How a model lives inside a bank.", design_system: DS })).data;
check(plan.canvas?.width === 1080 && plan.canvas?.height === 1350, `plan: ${plan.canvas.width}x${plan.canvas.height}, family ${plan.family}`);
check(/fetch_assets/.test(plan.next || ""), "plan points to fetch_assets next");

const t0 = Date.now();
const assets = await call("fetch_assets", {
  design_system: DS,
  images: [{ name: "hero", query: "bank analyst reviewing financial report", orientation: "landscape", use: "bottom band of the cover", background: "#011F49" }],
  icons: [{ name: "inventory", query: "database" }, { name: "validate", query: "shield check" }, { name: "monitor", query: "chart line" }],
});
const a = assets.data;
check(a.images[0].ref === "hero" && a.images[0].alternatives.length, `fetch_assets: hero = "${a.images[0].found}" (${a.images[0].grade}), alts ${a.images[0].alternatives.join(", ")}`);
check(a.icons.every((x) => x.ref), `icons: ${a.icons.map((x) => `${x.ref}=${x.icon}`).join(", ")}`);
check(assets.imgs.length === 1, `contact sheet returned to the LLM (${Math.round((Date.now() - t0) / 1000)}s)`);
if (assets.imgs[0]) fs.writeFileSync(path.join(OUT, "live-asset-sheet.jpg"), Buffer.from(assets.imgs[0].data, "base64"));

await call("new_file", { name: `${DS} assets live test` });
const applied = (await call("apply_design_system", { id: DS })).data;
console.log("      fonts:", JSON.stringify(applied.fonts));

const made = (await call("create_design", {
  name: "One credit model - cover", width: 1080, height: 1350, design_system: DS, props: { fill: "#011F49" },
  children: [
    { type: "text", name: "Eyebrow", x: 48, y: 260, width: 900, text: "THE UNMANAGED MODEL", props: { fontFamily: "Poppins", fontStyle: "SemiBold", fontSize: 18, fill: "#FF9702", letterSpacing: 2 } },
    { type: "text", name: "Headline", x: 48, y: 300, width: 900, text: "One credit model,\nfive checkpoints", props: { fontFamily: "Poppins", fontStyle: "Medium", fontSize: 85, fill: "#FFFFFF" } },
    { type: "text", name: "Body", x: 48, y: 520, width: 760, text: "How a model lives inside a bank, from the first request to the latest review.", props: { fontFamily: "Poppins", fontStyle: "Light", fontSize: 30, fill: "#FFFFFF" } },
    { type: "text", name: "Page", x: 48, y: 1290, width: 100, text: "1/6", props: { fontFamily: "Poppins", fontSize: 21, fill: "#FFFFFF" } },
    { type: "text", name: "Hashtag", x: 620, y: 1290, width: 412, text: "#ManageEveryModel with Aptivaa", props: { fontFamily: "Poppins", fontSize: 21, fill: "#FFFFFF", textAlign: "right" } },
  ],
})).data;
check(made.design != null, `create_design: ${made.design}, observer ${made.observer}`);

const img = (await call("place_image", { ref: "hero", parent: made.design, x: 0, y: 760, width: 1080, height: 500, name: "Hero photo" })).data;
check(img.id != null && /editable/.test(img.grade), `place_image by ref: ${img.grade}`);
let ix = 48;
for (const r of ["inventory", "validate", "monitor"]) {
  const ic = (await call("place_icon", { ref: r, parent: made.design, x: ix, y: 650, size: 64 })).data;
  check(ic.id != null, `place_icon ${r}: ${ic.icon} ${ic.color}`);
  ix += 96;
}
const logo = (await call("place_logo", { parent: made.design, background: "#011F49" })).data;
check(logo.id != null && logo.variant === "dark", `place_logo: ${logo.variant} at ${logo.x},${logo.y} ${logo.width}x${logo.height}`);

const final = await call("preview", { ids: [made.design], scale: 0.5 });
if (final.imgs[0]) fs.writeFileSync(path.join(OUT, "live-aptiva-cover.png"), Buffer.from(final.imgs[0].data, "base64"));
const after = (await call("review_design", { id: made.design })).data;
console.log("final observer:", after.observer); for (const f of after.findings || []) console.log("      " + f);
console.log(failed ? `FAILED ${failed}` : "ALL PASSED");
await client.close();
process.exit(failed ? 1 : 0);
