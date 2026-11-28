import { api, apiLines } from "./util.js";
import { logAction } from "./alerts.svelte.js";

const KEEP = 256 * 1024;
export const runs = $state({});
export const detach = $state({});
const watching = new Map();

const rowOf = (command, title) => ({ command, label: title, state: "run", code: null, reason: "", out: "", truncated: false, ms: 0 });

export async function watchPkg(server, onend = null) {
  const id = server.id;
  if (watching.has(id)) return;
  const ctl = new AbortController();
  watching.set(id, ctl);
  let end = null;
  try {
    await apiLines("/pkg/watch", { id }, m => {
      if ("detach" in m) return void (detach[id] = !!m.detach);
      if (m.none && runs[id] && runs[id].row.state === "run") delete runs[id];
      if (m.run) {
        const cur = runs[id];
        if (!cur || cur.row.state !== "run" || cur.row.command !== m.run.command) runs[id] = { row: rowOf(m.run.command, ""), term: "", title: "", ask: "" };
        else cur.row.out = "";
      }
      const cur = runs[id];
      if (!cur) return;
      if (m.o != null) cur.row.out = (cur.row.out + m.o).slice(-KEEP);
      if (m.end) end = m.end;
    }, ctl.signal);
  } catch (e) {
    if (!ctl.signal.aborted && runs[id] && runs[id].row.state === "run") runs[id].row.reason = e.message || "error";
  }
  watching.delete(id);
  const cur = runs[id];
  if (!end || !cur) return;
  const row = cur.row;
  if (end.detached) return;
  row.state = end.state === "done" ? "done" : end.state === "stopped" ? "stopped" : "failed";
  row.code = end.code == null ? null : end.code;
  row.reason = end.reason || "";
  row.truncated = !!end.truncated;
  cur.ask = "";
  logAction(server, row.label || row.command, row.state === "done" && row.code === 0);
  if (onend) onend(row);
}

export function leavePkg(id) {
  const ctl = watching.get(id);
  if (ctl) ctl.abort();
}

export async function startPkg(server, command, term, title, onend, onterm = null) {
  const id = server.id;
  runs[id] = { row: { ...rowOf(command, title), state: "wait" }, term, title, ask: "" };
  try {
    await api("/pkg/start", { id, command });
  } catch (e) {
    if (e.message === "pkg_term" && onterm) {
      detach[id] = false;
      delete runs[id];
      return onterm();
    }
    runs[id].row.state = "failed";
    runs[id].row.reason = e.message || "error";
    return;
  }
  runs[id].row.state = "run";
  leavePkg(id);
  while (watching.has(id)) await new Promise(r => setTimeout(r, 50));
  await watchPkg(server, onend);
}

export async function stopPkg(server) {
  const cur = runs[server.id];
  if (!cur) return;
  try {
    const r = await api("/pkg/stop", { id: server.id, ...(cur.ask ? { seen: cur.ask } : {}) });
    cur.ask = r.ok ? "" : r.command;
  } catch (e) {
    cur.ask = "";
    cur.row.reason = e.message || "error";
  }
}

export const cancelStop = id => runs[id] && (runs[id].ask = "");
