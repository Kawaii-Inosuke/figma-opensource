// Brand analysis: runs the brand-agents pipeline (../brand-agents, Python + Strands Agents) on a folder of a
// client's past designs; the result is installed as a design system in ../design-systems/<id>/.
// A run takes minutes (longer on a local model), so it runs in the background and is polled.
import { spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { ROOT, findUp } from "./app.js";

export const AGENTS_DIR = process.env.BRAND_AGENTS_DIR || path.resolve(ROOT, "..", "brand-agents");
// Machine tooling (uv cache, python, ollama) sits in a .toolchain folder somewhere above the repo.
const TOOLCHAIN = findUp(".toolchain") || path.resolve(ROOT, "..", ".toolchain");
const jobs = new Map(); // id -> { proc, started, exit }

function uvPath() {
  if (process.env.DESIGN_CANVAS_UV) return process.env.DESIGN_CANVAS_UV;
  const local = "D:\\91Ninjas\\uv.exe";
  return fs.existsSync(local) ? local : "uv";
}

export function slug(s) {
  return String(s).toLowerCase().replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "") || "brand";
}

export function start({ folder, id, name, provider, model, fresh }) {
  if (!fs.existsSync(folder) || !fs.statSync(folder).isDirectory()) throw new Error(`not a folder: ${folder}`);
  if (!fs.existsSync(path.join(AGENTS_DIR, "pyproject.toml"))) throw new Error(`brand-agents not found at ${AGENTS_DIR}`);
  id = slug(id || path.basename(folder));
  const running = jobs.get(id);
  if (running && running.exit === undefined) throw new Error(`analysis of "${id}" is already running; check analyze_brand_status`);
  const runDir = path.join(AGENTS_DIR, "runs", id);
  fs.mkdirSync(runDir, { recursive: true });
  fs.rmSync(path.join(runDir, "progress.log"), { force: true });
  const args = ["run", "brand-agents", "analyze", folder, "--id", id];
  if (name) args.push("--name", name);
  if (provider) args.push("--provider", provider);
  if (model) args.push("--model", model);
  if (fresh) args.push("--fresh");
  const tmp = findUp(".build-tmp") || "";
  const env = { ...process.env, PYTHONIOENCODING: "utf-8", PYTHONUTF8: "1" };
  if (fs.existsSync(TOOLCHAIN)) {
    env.UV_CACHE_DIR ||= path.join(TOOLCHAIN, "uv-cache");
    env.UV_PYTHON_INSTALL_DIR ||= path.join(TOOLCHAIN, "uv-python");
    if (fs.existsSync(tmp)) env.TEMP = env.TMP = tmp;
  }
  const log = fs.openSync(path.join(runDir, "run.log"), "w");
  const proc = spawn(uvPath(), args, { cwd: AGENTS_DIR, env, stdio: ["ignore", log, log], windowsHide: true });
  const job = { proc, started: Date.now(), exit: undefined };
  proc.on("exit", (code) => { job.exit = code; fs.closeSync(log); });
  proc.on("error", (e) => { job.exit = -1; fs.appendFileSync(path.join(runDir, "run.log"), `\nspawn error: ${e.message}\n`); });
  jobs.set(id, job);
  return { id, runDir, message: `Analysis of ${folder} started as "${id}". Poll analyze_brand_status every minute or two.` };
}

export function status(id) {
  id = slug(id);
  const runDir = path.join(AGENTS_DIR, "runs", id);
  const read = (f) => (fs.existsSync(path.join(runDir, f)) ? fs.readFileSync(path.join(runDir, f), "utf8") : "");
  const progress = read("progress.log").trim().split(/\r?\n/).filter(Boolean);
  const job = jobs.get(id);
  const finished = progress.some((l) => / finished in /.test(l));
  const installed = fs.existsSync(path.join(ROOT, "design-systems", id, "DESIGN.md"));
  let state = job ? (job.exit === undefined ? "running" : job.exit === 0 ? "done" : "failed") : finished ? "done" : progress.length ? "stopped" : "unknown";
  const out = { id, state, installed, recent: progress.slice(-12) };
  if (state === "failed" || state === "stopped") out.error_tail = read("run.log").trim().split(/\r?\n/).slice(-15);
  if (job) out.minutes = +((Date.now() - job.started) / 60000).toFixed(1);
  if (installed && state === "done") {
    out.next = `Design system "${id}" is installed: get_design_system {id: "${id}"} to read it, apply_design_system to use it in a file.`;
    out.report = path.join(runDir, "design-system", "ANALYSIS.md");
  }
  return out;
}
