// Relays agent requests to the open editor page. The page owns the live
// document, so an agent and a person always edit the same project.
import { randomBytes, timingSafeEqual } from "node:crypto";
import { mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";

export const stateDirectory = () => process.env.AURORA_EDITOR_STATE_DIR || join(homedir(), ".aurora-editor");
const REQUEST_TIMEOUT = 45_000;

export class AgentRelay {
  #page = null;
  #pending = new Map();
  #file = null;
  token = randomBytes(32).toString("hex");

  /** Lets local MCP servers running as this user find and authenticate to this editor. */
  advertise(port) {
    const directory = stateDirectory();
    mkdirSync(directory, { recursive: true, mode: 0o700 });
    this.#file = join(directory, `${port}.json`);
    rmSync(this.#file, { force: true });
    writeFileSync(this.#file, JSON.stringify({ port, pid: process.pid, token: this.token }), { mode: 0o600 });
  }

  withdraw() {
    if (!this.#file) return;
    try {
      // A newer server may already have replaced the file.
      if (JSON.parse(readFileSync(this.#file, "utf8")).pid === process.pid) rmSync(this.#file, { force: true });
    } catch { /* already gone */ }
    this.#file = null;
  }

  authorized(request) {
    const given = Buffer.from(String(request.headers.authorization ?? ""));
    const expected = Buffer.from(`Bearer ${this.token}`);
    return given.length === expected.length && timingSafeEqual(given, expected);
  }

  get connected() { return this.#page !== null; }

  attach(response) {
    this.#page?.end("event: replaced\ndata: {}\n\n");
    this.#page = response;
    response.writeHead(200, { "Content-Type": "text/event-stream", "Cache-Control": "no-store" });
    response.write("event: ready\ndata: {}\n\n");
    const heartbeat = setInterval(() => response.write(": keep-alive\n\n"), 15_000);
    response.on("close", () => {
      clearInterval(heartbeat);
      if (this.#page === response) this.#page = null;
      for (const [id, entry] of this.#pending) if (entry.page === response) {
        this.#settle(id, { error: "The editor window closed or reloaded before it answered." });
      }
    });
  }

  call(method, params) {
    if (!this.#page) return Promise.resolve({ error: "No editor window is open. Open the editor, then try again." });
    // Unguessable, so only the page that received a request can answer it.
    const id = randomBytes(16).toString("hex");
    const page = this.#page;
    return new Promise((resolve) => {
      const timer = setTimeout(() => this.#settle(id, { error: "The editor did not answer in time." }), REQUEST_TIMEOUT);
      this.#pending.set(id, { resolve, timer, page });
      page.write(`event: request\ndata: ${JSON.stringify({ id, method, params })}\n\n`);
    });
  }

  answer({ id, result, error }) { this.#settle(id, error ? { error: String(error) } : { result }); }

  #settle(id, outcome) {
    const entry = this.#pending.get(id);
    if (!entry) return;
    this.#pending.delete(id);
    clearTimeout(entry.timer);
    entry.resolve(outcome);
  }
}
