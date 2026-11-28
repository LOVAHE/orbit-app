import { app, prefs } from "./store.svelte.js";
import { cacheDel, cacheGet, cachePut, idb, saveQuietly, store } from "./crypto.js";
import { logAction } from "./alerts.svelte.js";
import { api, apiLines, shq } from "./util.js";
import { errText, t } from "./i18n.svelte.js";

export const chats = $state({});
export const found = $state({});
const ctls = new Map();
const pool = new Map();
const timers = new Map();
const keyOf = (server, agent) => server.id + ":" + agent.id;
const PAST = 20;
const HIDE = 50;
const KEEP_ITEMS = 300;
const KEEP_BYTES = 300 * 1024;
let seq = 0;

function saved() {
  const p = prefs();
  return p.agentchat || (p.agentchat = {});
}

const recOf = (k, id) => "chat:" + k + ":" + id;
const MODELS = { claude: ["fable", "opus", "sonnet", "haiku"], codex: [] };
const ON_ASK = new Set(["agy"]);

function modelPrefs() {
  const p = prefs();
  return p.agentmodel || (p.agentmodel = {});
}

export const hasModels = (agent, server) => agent.id in MODELS || (!!server && seenOf(server, agent).length > 0);
export const modelOf = (server, agent) => (hasModels(agent, server) && modelPrefs()[keyOf(server, agent)]) || "";

const seenOf = (server, agent) => {
  const k = keyOf(server, agent);
  const own = modelPrefs()["#" + k];
  return Array.isArray(own) ? own : [];
};

function keepModels(server, agent, list) {
  if (!server || !agent || !Array.isArray(list) || !list.length) return;
  const next = list.filter(m => m && typeof m.id === "string" && /^[A-Za-z0-9][A-Za-z0-9._:/[\]-]{0,79}$/.test(m.id)).slice(0, 40).map(m => ({ id: m.id, name: typeof m.name === "string" && m.name ? m.name.slice(0, 60) : m.id }));
  if (!next.length) return;
  const all = modelPrefs();
  const k = "#" + keyOf(server, agent);
  if (JSON.stringify(all[k]) === JSON.stringify(next)) return;
  all[k] = next;
  saveQuietly();
}

export function modelChoices(server, agent) {
  const got = seenOf(server, agent);
  const known = got.length ? got : (MODELS[agent.id] || []).map(m => ({ id: m, name: m }));
  const own = (modelPrefs()["+" + agent.id] || []).filter(m => !known.some(k => k.id === m)).map(m => ({ id: m, name: m }));
  const cur = modelOf(server, agent);
  const kept = cur && !known.some(k => k.id === cur) && !own.some(o => o.id === cur) ? [{ id: cur, name: cur }] : [];
  return [...known, ...own, ...kept];
}

export function setModel(server, agent, model) {
  const m = (model || "").trim();
  if (m && !/^[A-Za-z0-9][A-Za-z0-9._:/[\]-]{0,79}$/.test(m)) return false;
  const all = modelPrefs();
  const k = keyOf(server, agent);
  if (m) all[k] = m;
  else delete all[k];
  if (m && !(MODELS[agent.id] || []).includes(m) && !seenOf(server, agent).some(g => g.id === m)) all["+" + agent.id] = [m, ...(all["+" + agent.id] || []).filter(x => x !== m)].slice(0, 5);
  saveQuietly();
  return true;
}

function blank(k, s = {}) {
  return { key: k, items: [], running: false, session: s.session || "", title: s.title || "", dir: s.dir || "~", at: s.at || 0, argv: null, tokens: null, n: 0, src: "", cut: false, loading: false };
}

function pooled(k) {
  if (!pool.has(k)) pool.set(k, new Set());
  return pool.get(k);
}

export function chatOf(server, agent) {
  const k = keyOf(server, agent);
  if (!chats[k]) {
    chats[k] = blank(k, saved()[k] || {});
    pooled(k).add(chats[k]);
  }
  return chats[k];
}

const busyOf = (server, agent) => [...pooled(keyOf(server, agent))].some(x => x.running);

function forgetRecords(k, ids) {
  for (const id of ids) if (id) cacheDel(recOf(k, id));
}

function remember(server, agent, c) {
  const all = saved();
  const k = keyOf(server, agent);
  const cur = all[k] || {};
  if (chats[k] !== c) {
    if (!c.session) return;
    if (cur.session === c.session) {
      all[k] = { ...cur, title: c.title || cur.title || "", at: c.at || cur.at || 0 };
    } else {
      const old = cur.past || [];
      const past = [{ id: c.session, title: c.title || "", at: c.at || 0 }, ...old.filter(p => p.id !== c.session)].sort((a, b) => (b.at || 0) - (a.at || 0));
      forgetRecords(k, past.slice(PAST).map(p => p.id));
      all[k] = { ...cur, past: past.slice(0, PAST) };
    }
    saveQuietly();
    return;
  }
  if (cur.session === c.session && cur.dir === c.dir && (cur.title || "") === (c.title || "") && (cur.at || 0) === (c.at || 0)) return;
  let past = cur.past || [];
  if (cur.session && cur.session !== c.session) past = [{ id: cur.session, title: cur.title || "", at: cur.at || 0 }, ...past];
  past = past.filter(p => p.id !== c.session);
  forgetRecords(k, past.slice(PAST).map(p => p.id));
  past = past.slice(0, PAST);
  const next = { session: c.session, dir: c.dir, title: c.title || "", at: c.at || 0, past };
  if (cur.hide) next.hide = cur.hide;
  all[k] = next;
  saveQuietly();
}

function trimmed(items) {
  let out = items.slice(-KEEP_ITEMS).map(x => (x.streamed ? { ...x, streamed: false } : x));
  let text = JSON.stringify(out);
  while (out.length > 1 && text.length > KEEP_BYTES) {
    out = out.slice(Math.ceil(out.length / 10));
    text = JSON.stringify(out);
  }
  if (text.length > KEEP_BYTES) out = [];
  return out;
}

function persistNow(c) {
  clearTimeout(timers.get(c));
  timers.delete(c);
  if (!c.session) return;
  cachePut(recOf(c.key, c.session), { items: trimmed($state.snapshot(c.items)), tokens: c.tokens }).catch(() => {});
}

function persist(c) {
  if (!c.session || timers.has(c)) return;
  timers.set(
    c,
    setTimeout(() => {
      timers.delete(c);
      persistNow(c);
    }, 1000),
  );
}

function numbered(items) {
  let top = 0;
  for (const x of items) if (x.run > top) top = x.run;
  const base = seq;
  seq += top;
  return items.map(x => ({ ...x, run: (x.run || 0) + base }));
}

function fromRecord(entries) {
  const tmp = { items: [], tokens: null };
  let run = ++seq;
  for (const e of entries) {
    if (!e || !e.ev || e.ev.k === "session") continue;
    if (e.ev.k === "prompt" && tmp.items.length) run = ++seq;
    const at = Date.parse(e.at || "") || 0;
    apply(null, null, tmp, e.ev, run, at);
  }
  return tmp;
}

export async function restore(server, agent, c, picked = false) {
  const id = c.session;
  if (!id || c.running || c.loading) return;
  c.loading = true;
  const k = keyOf(server, agent);
  const still = () => c.session === id && !c.running;
  if (!c.items.length) {
    const hit = await cacheGet(recOf(k, id));
    if (hit && Array.isArray(hit.items) && still() && !c.items.length) {
      c.items = numbered(hit.items);
      if (hit.tokens != null) c.tokens = hit.tokens;
      c.src = "cache";
    }
  }
  if (!picked && ON_ASK.has(agent.id)) {
    if (still() && !c.items.length) c.src = "none";
    c.loading = false;
    return;
  }
  try {
    const r = await api("/agentlog", { id: server.id, agent: agent.id, path: agent.path, session: id, dir: c.dir });
    if (r.found && r.items && r.items.length && still()) {
      const got = fromRecord(r.items);
      c.items = got.items;
      if (got.tokens != null) c.tokens = got.tokens;
      c.src = "server";
      c.cut = !!r.truncated;
      persistNow(c);
    }
  } catch (e) {}
  if (still() && !c.items.length) c.src = "none";
  c.loading = false;
}

export function convList(server, agent) {
  const k = keyOf(server, agent);
  const cur = chats[k];
  const s = saved()[k] || {};
  const hide = new Set(s.hide || []);
  const running = new Set([...pooled(k)].filter(x => x.running && x.session).map(x => x.session));
  const rows = [];
  const seen = new Set();
  const add = (id, title, at, conv) => {
    if (id && (seen.has(id) || hide.has(id))) return;
    if (id) seen.add(id);
    rows.push({ id, title, at: at || 0, conv, current: conv ? conv === cur : !!cur && cur.session === id, running: conv ? conv.running : running.has(id) });
  };
  if (cur && !cur.session && (cur.running || cur.items.length)) add("", cur.title, cur.at, cur);
  for (const x of pooled(k)) if (x !== cur && x.running && !x.session) add("", x.title, x.at, x);
  if (cur && cur.session) add(cur.session, cur.title, cur.at, null);
  for (const p of s.past || []) add(p.id, p.title, p.at, null);
  for (const p of found[k] || []) add(p.id, p.title, p.at, null);
  return rows.sort((a, b) => b.at - a.at);
}

export async function refreshList(server, agent) {
  const k = keyOf(server, agent);
  const c = chatOf(server, agent);
  try {
    const r = await api("/agentlog", { id: server.id, agent: agent.id, path: agent.path, dir: c.dir, list: true });
    found[k] = Array.isArray(r.list) ? r.list.slice(0, PAST) : [];
  } catch (e) {
    found[k] = found[k] || [];
  }
}

export function switchTo(server, agent, row) {
  const k = keyOf(server, agent);
  const cur = chatOf(server, agent);
  if (row.conv === cur || (!row.conv && row.id && cur.session === row.id)) return cur;
  persistNow(cur);
  let next = row.conv || [...pooled(k)].find(x => x.session === row.id);
  if (!cur.running) pooled(k).delete(cur);
  chats[k] = next || blank(k, { session: row.id, title: row.title, dir: cur.dir, at: row.at });
  next = chats[k];
  pooled(k).add(next);
  remember(server, agent, next);
  restore(server, agent, next, true);
  return next;
}

export function forget(server, agent, row) {
  const k = keyOf(server, agent);
  const cur = chatOf(server, agent);
  if (row.running || !row.id) return;
  const all = saved();
  const s = all[k] || {};
  const known = s.session === row.id || (s.past || []).some(p => p.id === row.id);
  if ((found[k] || []).some(p => p.id === row.id)) {
    found[k] = found[k].filter(p => p.id !== row.id);
    s.hide = [row.id, ...(s.hide || []).filter(x => x !== row.id)].slice(0, HIDE);
  }
  s.past = (s.past || []).filter(p => p.id !== row.id);
  for (const x of [...pooled(k)]) if (x.session === row.id && x !== cur) pooled(k).delete(x);
  if (cur.session === row.id) {
    clearTimeout(timers.get(cur));
    timers.delete(cur);
    Object.assign(cur, { items: [], session: "", title: "", tokens: null, at: 0, src: "" });
    Object.assign(s, { session: "", title: "", at: 0, dir: cur.dir });
  }
  all[k] = s;
  if (known || s.hide) saveQuietly();
  cacheDel(recOf(k, row.id));
}

export async function dropChatOrphans() {
  try {
    const live = new Set();
    const ids = new Set(app.vault.servers.map(s => s.id));
    for (const k of Object.keys(modelPrefs())) if (!k.startsWith("+") && !ids.has(k.replace(/^#/, "").slice(0, k.replace(/^#/, "").lastIndexOf(":")))) delete modelPrefs()[k];
    for (const [k, s] of Object.entries(saved())) {
      if (!ids.has(k.slice(0, k.lastIndexOf(":")))) continue;
      if (s.session) live.add(recOf(k, s.session));
      for (const p of s.past || []) live.add(recOf(k, p.id));
    }
    for (const c of Object.values(chats)) if (c.session && ids.has(c.key.slice(0, c.key.lastIndexOf(":")))) live.add(recOf(c.key, c.session));
    const keys = await idb((await store("readonly")).getAllKeys());
    for (const key of keys) if (typeof key === "string" && key.startsWith("chat:") && !live.has(key)) await cacheDel(key);
  } catch (e) {}
}

export function errOf(it) {
  if (it.text) return it.text;
  if (it.exit != null) return t("ag.exit", { n: it.exit });
  if (it.code === "nodir") return t("ag.nodir");
  if (it.code === "timeout") return t("ag.timeout");
  if (it.code === "nostart") return t("ag.nostart");
  if (it.code === "toolong") return t("ag.toolong");
  return errText(it.code);
}

export const commandText = argv => (argv || []).map(a => (/^[\w@%+=:,./-]+$/.test(a) ? a : shq(a))).join(" ");

export async function preview(server, agent, c) {
  try {
    const r = await api("/agentchat", { dry: true, id: server.id, agent: agent.id, path: agent.path, dir: c.dir, resume: c.session || null, model: modelOf(server, agent) || null });
    c.argv = r.argv;
  } catch (e) {
    c.argv = null;
  }
}

export function setDir(server, agent, c, dir) {
  c.dir = dir.trim() || "~";
  remember(server, agent, c);
}

export function fresh(server, agent, c) {
  const k = keyOf(server, agent);
  if (c.running) {
    if (chats[k] !== c) return;
    chats[k] = blank(k, { dir: c.dir });
    pooled(k).add(chats[k]);
    remember(server, agent, chats[k]);
    return;
  }
  persistNow(c);
  c.items = [];
  c.session = "";
  c.title = "";
  c.tokens = null;
  c.at = 0;
  c.src = "";
  remember(server, agent, c);
}

const last = (c, pred) => {
  for (let i = c.items.length - 1; i >= 0; i--) if (pred(c.items[i])) return c.items[i];
  return null;
};

function apply(server, agent, c, ev, run, at = Date.now()) {
  if (ev.k === "session") {
    c.session = ev.id;
    remember(server, agent, c);
  } else if (ev.k === "prompt") {
    c.items.push({ t: "me", text: ev.text, at, run });
  } else if (ev.k === "text") {
    const tail = c.items[c.items.length - 1];
    if (ev.delta && tail && tail.t === "text" && tail.streamed && tail.mid === ev.id) tail.text += ev.text;
    else if (!ev.delta && tail && tail.t === "text" && tail.streamed && ev.id && tail.mid === ev.id) {
      tail.text = ev.text;
      tail.streamed = false;
    } else c.items.push({ t: "text", mid: ev.id, text: ev.text, streamed: ev.delta, at, run });
  } else if (ev.k === "reasoning") {
    c.items.push({ t: "reason", text: ev.text, at, run });
  } else if (ev.k === "tool") {
    c.items.push({ t: "tool", id: ev.id, name: ev.name, show: ev.show, input: ev.input, output: "", error: false, exit: null, done: false, at, run });
  } else if (ev.k === "tool_result") {
    const tool = last(c, x => x.t === "tool" && x.id === ev.id && x.run === run);
    if (tool) Object.assign(tool, { output: ev.output, error: ev.error, exit: ev.exit, done: ev.done });
    else c.items.push({ t: "tool", id: ev.id, name: "", show: "", input: null, output: ev.output, error: ev.error, exit: ev.exit, done: ev.done, at, run });
  } else if (ev.k === "permission") {
    c.items.push({ t: "perm", tool: ev.tool, text: ev.text, input: ev.input, at, run });
  } else if (ev.k === "error" && ev.code) {
    c.items.push({ t: "err", text: ev.text, cause: ev.code, at, run });
  } else if (ev.k === "error") {
    c.items.push({ t: "err", text: ev.text, at, run });
  } else if (ev.k === "done") {
    if (ev.tokens != null) c.tokens = ev.tokens;
    const said = c.items.some(x => x.run === run && x.t === "text" && x.text.trim());
    c.items.push({ t: "done", ok: ev.ok, text: said ? "" : ev.text || "", ms: ev.duration_ms, cost: ev.cost_usd, turns: ev.turns, tokens: ev.tokens, at, run });
  } else if (ev.k === "ask") {
    c.items.push({ t: "ask", id: ev.id, kind: ev.kind, title: ev.title || "", text: ev.text || "", detail: ev.detail || "", options: ev.options || [], questions: ev.questions || [], rid: (server && c.rid) || "", state: server ? "wait" : "gone", key: "", fail: "", at, run });
  } else if (ev.k === "settled") {
    const ask = last(c, x => x.t === "ask" && x.id === ev.id && x.run === run);
    if (ask) Object.assign(ask, { state: ev.gone ? "gone" : "done", key: ev.key || "", label: ev.label || "" });
  } else if (ev.k === "output") {
    const tool = last(c, x => x.t === "tool" && x.id === ev.id && x.run === run);
    if (tool && !tool.done) tool.output += ev.text;
  } else if (ev.k === "models") {
    keepModels(server, agent, ev.list);
    return;
  } else if (ev.k === "notice") {
    c.items.push({ t: "raw", kind: ev.kind, text: ev.text, at, run });
  } else {
    c.items.push({ t: "raw", kind: ev.kind || ev.k, text: ev.raw || JSON.stringify(ev), at, run });
  }
  if (ev.parent && ev.k !== "session" && ev.k !== "tool_result" && c.items.length && c.items[c.items.length - 1].run === run) c.items[c.items.length - 1].parent = ev.parent;
}

export async function send(server, agent, c, prompt) {
  if (c.running || !prompt.trim() || busyOf(server, agent)) return false;
  const ctl = new AbortController();
  ctls.set(c, ctl);
  pooled(keyOf(server, agent)).add(c);
  const run = ++seq;
  c.n = run;
  const started = Date.now();
  if (!c.session) c.title = prompt.trim().replace(/\s+/g, " ").slice(0, 80);
  c.items.push({ t: "me", text: prompt, at: started, run });
  c.running = true;
  c.src = "";
  c.at = started;
  if (c.session) remember(server, agent, c);
  let end = null;
  let fail = "";
  try {
    const body = { id: server.id, agent: agent.id, path: agent.path, dir: c.dir, resume: c.session || null, model: modelOf(server, agent) || null, prompt };
    await apiLines("/agentchat", body, m => {
      if (m.argv) c.argv = m.argv;
      if (m.run) c.rid = m.run;
      if (m.run) c.duplex = !!m.duplex;
      if (m.fallback) {
        c.duplex = false;
        c.items.push({ t: "note", key: "ag.oneway", at: Date.now(), run });
      }
      if (m.cut && !c.items.some(x => x.run === run && x.key === "ag.dropped")) c.items.push({ t: "note", key: "ag.dropped", at: Date.now(), run });
      if (m.ev) {
        apply(server, agent, c, m.ev, run);
        persist(c);
      }
      if (m.end) end = m;
    }, ctl.signal);
  } catch (e) {
    if (!ctl.signal.aborted) fail = e.message;
  }
  ctls.delete(c);
  for (const x of c.items) if (x.t === "ask" && x.run === run && (x.state === "wait" || x.state === "send")) x.state = "gone";
  c.rid = "";
  c.duplex = false;
  c.halting = false;
  const stopped = ctl.signal.aborted || (end && end.stopped);
  const finished = c.items.find(x => x.run === run && x.t === "done");
  if (stopped) c.items.push({ t: "stop", at: Date.now(), run });
  else if (end && end.fail) c.items.push({ t: "err", code: end.fail, at: Date.now(), run });
  else if (fail || !end) c.items.push({ t: "err", code: fail || "failed", at: Date.now(), run });
  else if (!finished && end.code) c.items.push({ t: "err", exit: end.code, at: Date.now(), run });
  c.running = false;
  persistNow(c);
  if (chats[c.key] !== c && !c.session) pooled(c.key).delete(c);
  logAction(server, commandText(c.argv), !stopped && !!end && !end.fail && !fail && (finished ? finished.ok : !end.code));
  return true;
}

export function stop(c) {
  if (halt(c)) return;
  const ctl = ctls.get(c) || (c && c.key && [...pooled(c.key)].map(x => ctls.get(x)).find(Boolean));
  if (ctl) ctl.abort();
}

const HALT_MS = 45000;

function runningOf(c) {
  if (!c) return null;
  if (c.running) return c;
  return c.key ? [...pooled(c.key)].find(x => x.running) || null : null;
}

function halt(c) {
  const x = runningOf(c);
  if (!x || !x.rid || !x.duplex) return false;
  if (x.halting) return true;
  x.halting = true;
  const rid = x.rid;
  const cut = () => {
    if (x.running && x.rid === rid && ctls.get(x)) ctls.get(x).abort();
  };
  api("/agentchat/stop", { run: rid }).catch(cut);
  setTimeout(cut, HALT_MS);
  return true;
}

export const askLive = (c, it) => !!c && c.running && it.run === c.n && !!it.rid && it.rid === c.rid && (it.state === "wait" || it.state === "send");

export async function respond(c, it, pick) {
  if (!askLive(c, it) || it.state !== "wait") return false;
  it.state = "send";
  it.fail = "";
  try {
    await api("/agentchat/answer", { run: it.rid, request: it.id, choice: pick.choice ?? null, answers: pick.answers || {} });
    if (it.state === "send") it.state = "sent";
    return true;
  } catch (e) {
    if (it.state === "send") {
      const over = e.message === "no_request" || e.message === "no_run";
      it.state = over ? "gone" : "wait";
      it.fail = over ? "" : e.message || "error";
    }
    return false;
  }
}

export const waitingAsk = (c, run) => (c ? last(c, x => x.t === "ask" && x.run === run && askLive(c, x)) : null);
export const finishing = c => !!c && c.running && c.items.some(x => x.run === c.n && x.t === "done");
export const retryNotice = c => {
  const it = c && c.running && c.items.length ? c.items[c.items.length - 1] : null;
  return it && it.run === c.n && it.t === "raw" && it.kind === "retry" ? it.text || "" : "";
};
