// Client for the app's loopback control channel (docs/control-protocol.md in the app repo):
// newline-delimited JSON, one reply per request, the launch token on the first request.
import net from "node:net";

export class ControlError extends Error {}

export class Control {
  constructor({ port, token, host = "127.0.0.1" }) {
    this.port = port;
    this.token = token;
    this.host = host;
    this.sock = null;
    this.nextId = 1;
    this.pending = new Map();
    this.buf = "";
    this.sentToken = false;
  }

  async connect(timeoutMs = 3000) {
    if (this.sock && !this.sock.destroyed) return;
    await new Promise((resolve, reject) => {
      const s = net.createConnection({ host: this.host, port: this.port });
      const t = setTimeout(() => { s.destroy(); reject(new ControlError(`no app listening on port ${this.port}`)); }, timeoutMs);
      s.once("connect", () => { clearTimeout(t); resolve(); });
      s.once("error", (e) => { clearTimeout(t); reject(new ControlError(`cannot reach the app on port ${this.port}: ${e.message}`)); });
      s.setEncoding("utf8");
      s.on("data", (chunk) => this.#onData(chunk));
      s.on("close", () => this.#onClose());
      this.sock = s;
    });
    this.sentToken = false;
  }

  #onData(chunk) {
    this.buf += chunk;
    let nl;
    while ((nl = this.buf.indexOf("\n")) >= 0) {
      const line = this.buf.slice(0, nl);
      this.buf = this.buf.slice(nl + 1);
      if (!line.trim()) continue;
      let msg;
      try { msg = JSON.parse(line); } catch { continue; }
      const p = this.pending.get(msg.id);
      if (!p) {
        // id null: the app refused the connection (bad token, bad JSON). Fail everything waiting.
        if (msg.id == null) for (const q of this.pending.values()) q.reject(new ControlError(msg.error || "refused"));
        continue;
      }
      this.pending.delete(msg.id);
      msg.ok ? p.resolve(msg.result) : p.reject(new ControlError(msg.error || "error"));
    }
  }

  #onClose() {
    for (const p of this.pending.values()) p.reject(new ControlError("the app closed the connection"));
    this.pending.clear();
    this.sock = null;
    this.buf = "";
  }

  async request(method, params = {}, { timeoutMs } = {}) {
    for (let attempt = 0; ; attempt++) {
      try {
        await this.connect();
        return await this.#send(method, params, timeoutMs);
      } catch (e) {
        // One reconnect: the app drops idle connections after 60 s.
        if (attempt === 0 && e instanceof ControlError && /closed the connection|cannot reach/.test(e.message)) continue;
        throw e;
      }
    }
  }

  #send(method, params, timeoutMs) {
    const id = this.nextId++;
    const req = { id, method, params };
    if (!this.sentToken) { req.token = this.token; this.sentToken = true; }
    if (timeoutMs) req.timeoutMs = timeoutMs;
    return new Promise((resolve, reject) => {
      this.pending.set(id, { resolve, reject });
      this.sock.write(JSON.stringify(req) + "\n");
    });
  }

  execute(command, params = {}, { document, timeoutMs } = {}) {
    const p = { command, params, agent: "Claude" };
    if (document != null) p.document = document;
    return this.request("engine.execute", p, { timeoutMs });
  }

  close() { this.sock?.destroy(); }
}
