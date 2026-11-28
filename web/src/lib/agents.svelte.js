import { app } from "./store.svelte.js";
import { apiLines } from "./util.js";

export const agents = $state({});
const FRESH = 60000;

const merged = (old, next) =>
  !old ? next : { ...next, agents: next.agents.map(a => (a.checked ? a : old.agents.find(o => o.id === a.id && o.checked) || a)) };

export async function loadAgents(id, fresh) {
  const L = app.live[id];
  if (!L || L.state !== "live") return;
  if (!agents[id]) agents[id] = { report: null, error: "", at: 0, busy: false };
  const cur = agents[id];
  if (cur.busy || (!fresh && cur.report && Date.now() - cur.at < FRESH)) return;
  cur.busy = true;
  cur.error = "";
  const old = cur.report;
  let done = false;
  try {
    await apiLines("/agents", { id }, r => {
      cur.report = r.done ? r : merged(old, r);
      done = done || r.done;
    });
    if (!done) throw new Error("unreachable");
    cur.at = Date.now();
  } catch (e) {
    cur.error = e.message;
    cur.report = old;
  }
  cur.busy = false;
}
