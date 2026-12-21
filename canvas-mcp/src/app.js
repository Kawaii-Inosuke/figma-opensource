// Finds the running app or starts it with a control port and a token we chose, so the connector
// never has to look for the app's token file.
import { spawn } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { Control, ControlError } from "./control.js";

const HERE = path.dirname(fileURLToPath(import.meta.url));
export const ROOT = path.resolve(HERE, "..");
const STATE_DIR = path.join(os.homedir(), ".design-canvas");
const STATE = path.join(STATE_DIR, "control.json");

export function config() {
  fs.mkdirSync(STATE_DIR, { recursive: true });
  let s = {};
  try { s = JSON.parse(fs.readFileSync(STATE, "utf8")); } catch {}
  let changed = false;
  if (!s.token || s.token.length < 32) { s.token = crypto.randomBytes(32).toString("hex"); changed = true; }
  if (!s.port) { s.port = 7979; changed = true; }
  if (changed) fs.writeFileSync(STATE, JSON.stringify(s, null, 2), { mode: 0o600 });
  return {
    port: Number(process.env.DESIGN_CANVAS_PORT || s.port),
    token: process.env.DESIGN_CANVAS_TOKEN || s.token,
    exe: process.env.DESIGN_CANVAS_APP || s.exe || defaultExe(),
  };
}

/** The first `rel` found in ROOT's parent folders (nearest first), e.g. "target" or ".toolchain". */
export function findUp(rel, from = ROOT) {
  for (let dir = path.resolve(from, ".."); ; dir = path.dirname(dir)) {
    const p = path.join(dir, rel);
    if (fs.existsSync(p)) return p;
    if (path.dirname(dir) === dir) return null;
  }
}

function defaultExe() {
  // canvas-mcp lives inside the app's repo (figma-opensource/canvas-mcp), so the build is in ../target.
  const name = process.platform === "win32" ? "frameforge.exe" : "frameforge";
  const target = findUp("target") || path.resolve(ROOT, "..", "target");
  for (const p of [path.join(target, "release", name), path.join(target, "debug", name)]) if (fs.existsSync(p)) return p;
  return path.join(target, "release", name);
}

let control = null;

/** A connected control client; starts the app when nothing answers on the port. */
export async function app({ launch = true } = {}) {
  const cfg = config();
  if (control) {
    try { await control.request("window.list", {}); return control; } catch { control.close(); control = null; }
  }
  const c = new Control(cfg);
  try {
    await c.request("window.list", {});
    return (control = c);
  } catch (e) {
    c.close();
    if (!launch) throw e;
    if (/token/i.test(e.message)) {
      throw new ControlError(`something on port ${cfg.port} refused our token: an app started by someone else is using it. Close it, or set DESIGN_CANVAS_PORT.`);
    }
  }
  if (!fs.existsSync(cfg.exe)) throw new ControlError(`the app is not running and was not found at ${cfg.exe}. Build it (cargo build --release -p frameforge) or set DESIGN_CANVAS_APP.`);
  const child = spawn(cfg.exe, ["--control", String(cfg.port)], {
    env: { ...process.env, FRAMEFORGE_CONTROL_TOKEN: cfg.token },
    detached: true,
    stdio: "ignore",
    windowsHide: false,
  });
  child.unref();
  const deadline = Date.now() + 45_000;
  let last;
  while (Date.now() < deadline) {
    await new Promise((r) => setTimeout(r, 700));
    const t = new Control(cfg);
    try { await t.request("window.list", {}); return (control = t); } catch (e) { last = e; t.close(); }
  }
  throw new ControlError(`started ${cfg.exe} but it never answered on port ${cfg.port}: ${last?.message}`);
}
