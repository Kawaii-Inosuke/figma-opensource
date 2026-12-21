// Several files open: Claude works in the file the user names, else the one in front, and never switches tabs.
//   node test/multifile.js   (needs the app; starts it if needed)
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StdioClientTransport } from "@modelcontextprotocol/sdk/client/stdio.js";
import path from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const client = new Client({ name: "multifile", version: "0" });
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
const call = async (name, args = {}) => {
  const r = await client.callTool({ name, arguments: args });
  const txt = r.content.filter((c) => c.type === "text").map((c) => c.text).join("\n");
  let json = null; try { json = JSON.parse(txt); } catch {}
  return { err: r.isError ? txt : null, json, txt };
};
const check = (cond, msg) => { console.log(`${cond ? "✓" : "✗"} ${msg}`); if (!cond) failed++; };
const card = (title) => ({ name: title, width: 800, height: 400, props: { fill: "#E6F0FE", cornerRadius: 20 },
  children: [{ type: "text", name: "title", x: 40, y: 40, text: title, props: { fontSize: 40, textFills: "#0164F0" } }] });

const stamp = Date.now().toString(36).slice(-4);
const A = `Alpha Brief ${stamp}`, B = `Beta Deck ${stamp}`;
await call("new_file", { name: A });
await call("new_file", { name: B }); // B is now in front
const front = async () => (await call("list_files")).json.find((f) => f.inFront)?.name;
check((await front()) === B, `"${B}" is in front`);

// 1. user names the other file → design lands there, tab does not change
const r1 = await call("create_design", { ...card("Made in alpha"), file: `alpha brief ${stamp}` });
check(!r1.err && r1.json?.file === A, `named file: design went to "${r1.json?.file || r1.err}"`);
check((await front()) === B, `tab not switched: "${await front()}" still in front`);
const inA = (await call("current_file", { file: A })).json.designs.map((d) => d.name);
const inB = (await call("current_file", { file: B })).json.designs.map((d) => d.name);
check(inA.includes("Made in alpha") && !inB.includes("Made in alpha"), `alpha has it, beta does not`);

// 2. no file named → the file in front
const r2 = await call("create_design", card("Made in front"));
check(!r2.err && r2.json?.file === B, `no name: design went to the front file "${r2.json?.file || r2.err}"`);

// 3. partial name with every word matching one file
const r3 = await call("edit_design", { file: `beta ${stamp}`, label: "Recolour", commands: [{ command: "node.set", params: { ids: [r2.json.layerIds.title], props: { textFills: "#FF7A1A" } } }] });
check(!r3.err && r3.json?.file === B, `partial name "beta ${stamp}" resolved to "${r3.json?.file || r3.err}"`);

// 4. ambiguous and unknown names are refused with the list of files, never guessed
const r4 = await call("current_file", { file: stamp });
check(!!r4.err && /several open files/.test(r4.err), `ambiguous name refused: ${(r4.err || "").slice(0, 90)}…`);
const r5 = await call("current_file", { file: "gamma zzz" });
check(!!r5.err && /no open file matches/.test(r5.err), `unknown name refused: ${(r5.err || "").slice(0, 90)}…`);

await client.close();
console.log(failed ? `\nMULTIFILE: ${failed} FAILED` : "\nMULTIFILE: PASSED");
process.exit(failed ? 1 : 0);
