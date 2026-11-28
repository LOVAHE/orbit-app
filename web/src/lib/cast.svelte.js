import { apiLines } from "./util.js";
import { logAction } from "./alerts.svelte.js";
import { app } from "./store.svelte.js";

export const QUIET = Array.from({ length: 600 }, (_, i) => i + 1);
export const PARALLEL = 8;
const KEEP = 256 * 1024;

let opener = null;
export const setCastOpener = f => (opener = f);
export const openCast = input => opener && opener(input);

export function castView(input, from) {
  const targets = (input && input.targets) || [];
  return { name: "cast", id: null, cast: { title: (input && input.title) || "", targets }, from };
}

export function makeRow(server, command, label = "") {
  return { id: server.id, name: server.name || server.host, command, label, state: "wait", code: null, reason: "", ms: 0, out: "", truncated: false, t0: 0, ctl: null };
}

async function runOne(row, server, secs) {
  row.state = "run";
  row.t0 = Date.now();
  row.ctl = new AbortController();
  let end = null;
  try {
    await apiLines("/cast", { id: row.id, command: row.command, secs }, m => {
      if (m.o != null) row.out = (row.out + m.o).slice(0, KEEP);
      if (m.t != null) row.ms = m.t;
      if (m.end) end = m.end;
    }, row.ctl.signal);
  } catch (e) {
    if (!row.ctl.signal.aborted) row.reason = e.message || "error";
  }
  row.ms = end ? end.ms : Date.now() - row.t0;
  row.ctl = null;
  if (end) {
    row.state = end.state === "done" ? "done" : end.state === "stopped" ? "stopped" : "failed";
    row.code = end.code == null ? null : end.code;
    row.reason = end.reason || "";
    row.truncated = !!end.truncated;
  } else row.state = row.reason ? "failed" : "stopped";
  if (server) logAction(server, row.label || (row.command.length > 200 ? row.command.slice(0, 200) + "…" : row.command), row.state === "done" && row.code === 0);
}

export async function runAll(rows, servers, secs) {
  let next = 0;
  const worker = async () => {
    while (next < rows.length) {
      const row = rows[next++];
      if (row.state !== "wait") continue;
      await runOne(row, servers.find(s => s.id === row.id), secs);
    }
  };
  await Promise.all(Array.from({ length: Math.min(PARALLEL, rows.length) }, worker));
}

export function stopAll(rows) {
  for (const row of rows) {
    if (row.state === "wait") row.state = "stopped";
    if (row.ctl) row.ctl.abort();
  }
}
