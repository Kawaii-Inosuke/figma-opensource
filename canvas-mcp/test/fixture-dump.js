// Makes a small design in the running app (starting it if needed) and saves what node.get returns,
// as a fixture for design-copilot's observer tests.   node test/fixture-dump.js <out.json> [image.png]
import fs from "node:fs";
import { app } from "../src/app.js";

const [out, image] = process.argv.slice(2);
const c = await app();
await c.execute("file.new", { name: "copilot fixture" });
const list = await c.execute("doc.list");
const doc = (Array.isArray(list) ? list : []).find((d) => d.active) || list[list.length - 1];
const r = await c.execute("node.create", {
  type: "frame", name: "Fixture post", x: 0, y: 0, width: 1080, height: 1080, props: { fill: "#0B1F4B" },
  children: [
    { type: "text", name: "Title", x: 20, y: 80, width: 900, text: "AI IS CHANGING CREDIT", props: { fontFamily: "Inter", fontStyle: "Bold", fontSize: 61, fill: "#FFFFFF" } },
    { type: "text", name: "Body", x: 80, y: 260, width: 700, text: "Governance will decide who does it well", props: { fontFamily: "Arial", fontSize: 36, fill: "#3A3F55" } },
    { type: "rectangle", name: "Photo box", x: 80, y: 520, width: 920, height: 480, props: { fill: "#0045D4", cornerRadius: 24 } },
    { type: "rectangle", name: "Off canvas", x: 1000, y: 1000, width: 200, height: 200, props: { fill: "#FF00FF" } },
  ],
}, { document: doc.id });
console.log("create:", JSON.stringify(r).slice(0, 300));
const frameId = r.id ?? r.ids?.[0] ?? r.root;
if (image) {
  const box = (await c.request("node.get", { document: doc.id, id: frameId, depth: 2 })).children?.find((n) => n.name === "Photo box");
  const placed = await c.execute("image.place", { path: image, target: box.id, mode: "fill" }, { document: doc.id });
  console.log("image.place:", JSON.stringify(placed).slice(0, 300));
  await c.execute("fill.set", { ids: [box.id], index: 1, blend: "luminosity" }, { document: doc.id });
  await c.execute("image.adjust", { ids: [box.id], filters: { contrast: 0.2 } }, { document: doc.id });
}
const tree = await c.request("node.get", { document: doc.id, id: frameId, depth: 4 });
fs.writeFileSync(out, JSON.stringify({ document: doc.id, frame: frameId, tree }, null, 1));
console.log("wrote", out);
process.exit(0);
