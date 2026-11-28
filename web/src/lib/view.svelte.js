import { untrack } from "svelte";
import { api } from "./util.js";
import { app } from "./store.svelte.js";

export const views = $state({});

const keyOf = (id, kind) => id + ":" + kind;

export const viewOf = (id, kind) => views[keyOf(id, kind)] || null;

const asked = new Map();
const FAST = 200;
const SLOW = { jobs: 60000, security: 60000 };
SLOW.sites = 60000;
SLOW.firewall = 60000;
SLOW.topology = 60000;

export function paceOf(id, kind) {
  const s = app.vault.servers.find(x => x.id === id);
  const every = !s || s.interval == null ? 2000 : s.interval;
  return Math.max(every || FAST, SLOW[kind] || 0);
}

export async function loadView(id, kind, fresh) {
  const k = keyOf(id, kind);
  const have = views[k] && views[k].data;
  if (!fresh && Date.now() - (asked.get(k) || 0) < (have ? paceOf(id, kind) * 0.8 : FAST)) return;
  if (!views[k]) views[k] = { data: null, error: "", at: 0, busy: false };
  const cur = views[k];
  if (cur.busy) return;
  asked.set(k, Date.now());
  cur.busy = true;
  try {
    cur.data = await api("/view", { id, kind });
    cur.error = "";
    cur.at = Date.now();
  } catch (e) {
    cur.error = e.message;
  }
  asked.set(k, Date.now());
  cur.busy = false;
}

export function watchView(id, kind, least = 0) {
  let stopped = false;
  let timer = 0;
  const run = async () => {
    if (stopped) return;
    const L = app.live[id];
    if (L && L.state === "connecting") {
      timer = setTimeout(run, 400);
      return;
    }
    if (!document.hidden) await loadView(id, kind);
    if (!stopped) timer = setTimeout(run, Math.max(paceOf(id, kind), least));
  };
  untrack(run);
  return () => {
    stopped = true;
    clearTimeout(timer);
  };
}

export const viewText = (id, kind, a, b, n) => api("/view", { id, kind, a, b, n }).then(r => r.text);

export function age(iso) {
  const at = Date.parse(iso);
  return Number.isFinite(at) ? Math.max(0, (Date.now() - at) / 1000) : 0;
}

export function kubeSummary(d) {
  if (!d || d.error) return null;
  const bad = d.pods.filter(p => p.level !== "ok").sort((a, b) => (a.level === "down" ? 0 : 1) - (b.level === "down" ? 0 : 1));
  return {
    nodes: d.nodes.length,
    nodesReady: d.nodes.filter(n => n.ready).length,
    pods: d.pods.length,
    running: d.pods.filter(p => p.status === "Running").length,
    bad,
    restarts: d.pods.reduce((a, p) => a + p.restarts, 0),
  };
}
