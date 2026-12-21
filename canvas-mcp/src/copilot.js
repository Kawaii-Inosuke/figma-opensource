// design-copilot client: the script agents in ../design-copilot (planner, image/icon agents, colour grading,
// observer). No LLM and no API key. One Python worker is started on first use and kept warm (JSON lines).
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { ROOT, findUp } from "./app.js";

export const COPILOT_DIR = process.env.DESIGN_COPILOT_DIR || path.resolve(ROOT, "..", "design-copilot");
let worker = null;
let seq = 0;
const pending = new Map();

function uvPath() {
  if (process.env.DESIGN_CANVAS_UV) return process.env.DESIGN_CANVAS_UV;
  return fs.existsSync("D:\\91Ninjas\\uv.exe") ? "D:\\91Ninjas\\uv.exe" : "uv";
}

function start() {
  if (!fs.existsSync(path.join(COPILOT_DIR, "pyproject.toml"))) throw new Error(`design-copilot not found at ${COPILOT_DIR}`);
  const env = { ...process.env, PYTHONIOENCODING: "utf-8", PYTHONUTF8: "1" };
  const tc = findUp(".toolchain");
  if (tc) { env.UV_CACHE_DIR ||= path.join(tc, "uv-cache"); env.UV_PYTHON_INSTALL_DIR ||= path.join(tc, "uv-python"); }
  const tmp = findUp(".build-tmp");
  if (tmp) env.TEMP = env.TMP = tmp;
  const p = spawn(uvPath(), ["run", "--quiet", "design-copilot", "serve"], { cwd: COPILOT_DIR, env, stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
  let buf = "";
  let errTail = "";
  p.stdout.setEncoding("utf8");
  p.stdout.on("data", (chunk) => {
    buf += chunk;
    let i;
    while ((i = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, i); buf = buf.slice(i + 1);
      if (!line.trim()) continue;
      let msg; try { msg = JSON.parse(line); } catch { continue; }
      const h = pending.get(msg.id);
      if (!h) continue;
      pending.delete(msg.id); clearTimeout(h.timer);
      msg.error ? h.reject(new Error(`copilot: ${msg.error}`)) : h.resolve(msg.result);
    }
  });
  p.stderr.setEncoding("utf8");
  p.stderr.on("data", (d) => { errTail = (errTail + d).slice(-2000); });
  p.on("exit", (code) => {
    worker = null;
    for (const [, h] of pending) { clearTimeout(h.timer); h.reject(new Error(`copilot worker exited (${code}): ${errTail.trim().split("\n").slice(-3).join(" | ")}`)); }
    pending.clear();
  });
  return p;
}

/** Call a copilot method (see design-copilot/src/design_copilot/server.py METHODS). */
export function call(method, params = {}, { timeoutMs = 120_000 } = {}) {
  if (!worker) worker = start();
  const id = ++seq;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => { pending.delete(id); reject(new Error(`copilot ${method} timed out`)); }, timeoutMs);
    pending.set(id, { resolve, reject, timer });
    worker.stdin.write(JSON.stringify({ id, method, params }) + "\n");
  });
}

export function stop() { if (worker) { worker.stdin.end(); worker = null; } }

// ── the observer's memory of what the LLM did this session ──────────────────────────────────────────
const LOG = path.join(COPILOT_DIR, "cache", "session-log.jsonl");
export const session = { planned: new Set(), lastDesign: new Map(), images: new Map(), icons: new Map(), fetched: new Set(), copy: new Map(), nudged: new Set() };

export function log(event) {
  try {
    fs.mkdirSync(path.dirname(LOG), { recursive: true });
    fs.appendFileSync(LOG, JSON.stringify({ t: new Date().toISOString(), ...event }) + "\n");
  } catch {}
}

/** Compact observer report for a tool result: the score, the top findings, and the fixes. */
export function digest(r, max = 8) {
  return {
    observer: `${r.verdict} (score ${r.score}/100)`,
    findings: r.findings.slice(0, max).map((f) => `${f.severity.toUpperCase()} ${f.rule}${f.name ? ` [${f.name} #${f.node}]` : ""}: ${f.message}`),
    ...(r.findings.length > max ? { more: r.findings.length - max } : {}),
    ...(r.fix_commands.length ? { fix: `review_design {id: ${r.id}, fix: true} applies ${r.fix_commands.length} fix(es) in one undo step, or pass fix_commands to edit_design`, fix_commands: r.fix_commands } : {}),
  };
}
