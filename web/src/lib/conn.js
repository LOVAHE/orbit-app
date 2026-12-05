import { app, data, entry, keys, liveOf, TAB } from "./store.svelte.js";
import { cacheDel, cachePut, readVault, saved, saveQuietly, sealedConnect, whenStale } from "./crypto.js";
import { endAlerts, noteAlerts } from "./alerts.svelte.js";
import { locate, needsLocate } from "./place.js";
import { api, clamp, pctOf } from "./util.js";
import { applyPatch } from "./patch.js";
import { relook, watchedOf } from "./watched.js";
import { serverChanged, storedHistory } from "#mode";

const RETRY = [2000, 5000, 15000, 30000];
const FATAL = ["key_refused", "wrong_password", "password_off", "needs_code", "host_key_changed", "bad_key"];
let onSignedOut = () => {};
export const whenSignedOut = fn => (onSignedOut = fn);

const known = s => app.vault.servers.some(x => x.id === s.id);

function retry(s) {
  const D = entry(s.id);
  const L = liveOf(s.id);
  if (D.retryT || FATAL.includes(L.error)) return;
  const wait = RETRY[Math.min(D.tries, RETRY.length - 1)];
  D.tries++;
  D.retryT = setTimeout(() => {
    D.retryT = 0;
    if (known(s) && data.get(s.id) === D) connect(s, true);
  }, wait);
}

function bucket(D, d) {
  const m = Math.floor(Date.now() / 60000);
  let b = D.hist[D.hist.length - 1];
  if (!b || b.t !== m) {
    b = { t: m, cpu: 0, mem: 0, rx: 0, dsk: 0, n: 0 };
    D.hist.push(b);
    if (D.hist.length > 1440) D.hist.shift();
  }
  const k = b.n++;
  const avg = (old, v) => (old * k + v) / b.n;
  b.cpu = avg(b.cpu, d.cpu.total.pct);
  b.mem = avg(b.mem, pctOf(d.mem.used, d.mem.total));
  b.rx = avg(b.rx, d.net.rx_bps);
  if (d.storage.summary.total) b.dsk = pctOf(d.storage.summary.used, d.storage.summary.total);
}

const FAR_EVERY = 300000;
const num = v => typeof v === "number" && Number.isFinite(v);

export function fillHistory(s) {
  const D = data.get(s.id);
  if (!D || (D.farAt && Date.now() - D.farAt < FAR_EVERY)) return;
  const ask = storedHistory(s);
  if (!ask) return;
  D.farAt = Date.now();
  ask
    .then(list => {
      if (data.get(s.id) !== D || !Array.isArray(list)) return;
      D.far = list.filter(b => b && Number.isInteger(b.t) && ["cpu", "mem", "rx", "dsk"].every(k => num(b[k]))).slice(-1440);
      liveOf(s.id).tick++;
    })
    .catch(() => {});
}

export const FAR_TICK = FAR_EVERY + 1000;

export function series(id, key, minutes) {
  const D = data.get(id);
  const now = Math.floor(Date.now() / 60000) + 1;
  const slot = minutes / 40;
  const sum = new Array(40).fill(0);
  const cnt = new Array(40).fill(0);
  const own = D ? D.hist : [];
  const mine = new Set(own.map(b => b.t));
  for (const b of D && D.far ? [...D.far.filter(b => !mine.has(b.t)), ...own] : own) {
    const i = Math.floor((b.t - (now - minutes)) / slot);
    if (i >= 0 && i < 40) {
      sum[i] += b[key];
      cnt[i]++;
    }
  }
  return sum.map((v, i) => (cnt[i] ? v / cnt[i] : 0));
}

function ingest(s, D, L, d) {
  D.snap = d;
  D.tries = 0;
  L.state = "live";
  L.error = null;
  L.at = Date.now();
  const push = (a, v) => {
    a.push(clamp(v, 0, 100));
    if (a.length > 40) a.shift();
  };
  push(D.mem, pctOf(d.mem.used, d.mem.total));
  if (d.storage.summary.total) push(D.dsk, pctOf(d.storage.summary.used, d.storage.summary.total));
  if (!d.warming) {
    push(D.cpu, d.cpu.total.pct);
    const cores = d.cpu.cores || [];
    D.cores.length = cores.length;
    cores.forEach((k, i) => push((D.cores[i] = D.cores[i] || []), k.pct));
    D.rxRaw.push(d.net.rx_bps);
    if (D.rxRaw.length > 40) D.rxRaw.shift();
    const mx = Math.max(1, ...D.rxRaw);
    D.rx = D.rxRaw.map(v => (v / mx) * 100);
    bucket(D, d);
  }
  if (!d.warming && d.storage.summary.total && (!D.saved || L.at - D.saved > 10000)) {
    D.saved = L.at;
    cachePut(s.id, { at: L.at, snap: d, cpu: D.cpu, mem: D.mem, dsk: D.dsk, rxRaw: D.rxRaw, latency: L.latency, hist: D.hist }).catch(() => {});
  }
  try {
    noteAlerts(s);
    locate(s);
  } catch (e) {}
  if (document.hidden) D.unseen = true;
  else L.tick++;
}

async function measure(s, L) {
  let best = null;
  let hop = 0;
  try {
    for (let i = 0; i < 2; i++) {
      const from = performance.now();
      const r = await api("/ping", { id: s.id });
      if (r.gone) return;
      const total = performance.now() - from;
      if (best == null || total < best) {
        best = total;
        hop = r.ms;
      }
    }
  } catch (e) {}
  if (best == null || app.live[s.id] !== L) return;
  L.latency = Math.max(1, Math.round(best));
  L.hop = Math.min(L.latency, Math.max(0, Math.round(hop)));
}

const LINK = ["host", "port", "user", "key", "pin", "interval"];
const linkOf = s => JSON.stringify([...LINK.map(k => s[k] ?? null), s.sudo !== false]);
let syncing = null;
let heard = 0;

function heardGen(g) {
  if (g > heard) heard = g;
  if (heard > keys.gen && !syncing) resync();
}

function dropServer(id) {
  api("/disconnect", { id }).catch(() => {});
  forget(id);
  cacheDel(id);
  if (app.sheet && app.sheet.id === id) app.sheet = null;
  if (app.view.id === id) app.view = { range: 0, id: null, name: "list" };
}

export function resync(skip) {
  if (syncing) return skip ? syncing.then(read => (read ? undefined : resync(skip))) : syncing;
  let ok = false;
  syncing = (async () => {
    await saved();
    if (!skip && heard <= keys.gen) return false;
    const { gen, vault } = await readVault();
    if (gen < keys.gen) return false;
    keys.gen = gen;
    const had = new Map(app.vault.servers.map(s => [s.id, s]));
    const moved = [];
    const looked = [];
    const servers = vault.servers.map(f => {
      const old = had.get(f.id);
      if (!old) {
        moved.push(f.id);
        return f;
      }
      had.delete(f.id);
      if (JSON.stringify(old) === JSON.stringify(f)) return old;
      if (linkOf(old) !== linkOf(f)) moved.push(f.id);
      else if (JSON.stringify(watchedOf(old)) !== JSON.stringify(watchedOf(f))) looked.push(old);
      for (const k of Object.keys(old)) if (!(k in f)) delete old[k];
      return Object.assign(old, f);
    });
    for (const k of Object.keys(app.vault)) if (k !== "servers" && !(k in vault)) delete app.vault[k];
    for (const [k, v] of Object.entries(vault)) if (k !== "servers") app.vault[k] = v;
    app.vault.servers = servers;
    for (const id of had.keys()) dropServer(id);
    looked.forEach(relook);
    for (const s of app.vault.servers) {
      if (s.id === skip || !moved.includes(s.id)) continue;
      entry(s.id).tries = 0;
      connect(s, true);
    }
    ok = true;
    return true;
  })()
    .catch(() => false)
    .finally(() => {
      syncing = null;
      if (ok && heard > keys.gen) resync();
    });
  return syncing;
}

whenStale(() => resync(true));

export async function connect(s, resume, again) {
  const D = entry(s.id);
  const L = liveOf(s.id);
  const gen = ++D.gen;
  const mine = () => data.get(s.id) === D && D.gen === gen;
  clearTimeout(D.retryT);
  D.retryT = 0;
  clearTimeout(D.dog);
  if (D.es) D.es.close();
  L.state = "connecting";
  L.error = null;
  const every = s.interval == null ? 2000 : s.interval;
  const watch = () => {
    clearTimeout(D.dog);
    D.dog = setTimeout(() => mine() && connect(s), Math.max(20000, every * 3 + 12000));
  };
  try {
    const r = await sealedConnect({
      id: s.id, host: s.host, port: +s.port || 22, user: s.user, key: s.key, pin: s.pin || null,
      interval_ms: every, locate: needsLocate(s), tab: TAB, resume: !!resume, watch: watchedOf(s),
      sudo: s.sudo !== false, gen: keys.gen,
    });
    if (!mine()) return;
    clearInterval(D.pinger);
    D.pinger = setInterval(() => mine() && !document.hidden && L.state === "live" && measure(s, L), 20000);
    measure(s, L);
    if (!s.pin) {
      s.pin = r.fingerprint;
      saveQuietly();
      serverChanged(s);
    }
    let seq = 0;
    const open = () => {
      const es = (D.es = new EventSource("/api/stream/" + s.id));
      seq = 0;
      watch();
      es.addEventListener("vault", ev => {
        if (!mine()) return es.close();
        try {
          heardGen(JSON.parse(ev.data).vault);
        } catch (e) {}
      });
      es.onmessage = ev => {
        if (!mine()) return es.close();
        const m = JSON.parse(ev.data);
        if (m.closed) {
          es.close();
          clearTimeout(D.dog);
          L.state = "closed";
          L.error = m.closed === "closed" ? null : m.closed;
          L.tick++;
          noteAlerts(s);
          retry(s);
          return;
        }
        if (!m.snap && (!seq || m.seq !== seq + 1 || !D.snap)) {
          es.close();
          return open();
        }
        seq = m.seq;
        watch();
        ingest(s, D, L, m.snap || applyPatch(D.snap, m.p, m.x));
      };
      es.onerror = () => {
        if (!mine() || es.readyState !== 2) return;
        clearTimeout(D.dog);
        L.state = "closed";
        L.tick++;
        noteAlerts(s);
        retry(s);
      };
    };
    open();
  } catch (e) {
    if (!mine()) return;
    if (e.message === "signed_out") return onSignedOut();
    if (e.message === "stale" && !again) {
      await resync(s.id);
      const f = app.vault.servers.find(x => x.id === s.id);
      if (f && mine()) connect(f, resume, true);
      return;
    }
    L.state = "error";
    L.error = e.message;
    retry(s);
    L.tick++;
    noteAlerts(s);
  }
}

export function forget(id) {
  const D = data.get(id);
  if (D) {
    clearTimeout(D.retryT);
    clearInterval(D.pinger);
    clearTimeout(D.dog);
    if (D.es) D.es.close();
  }
  data.delete(id);
  delete app.live[id];
  endAlerts(id);
}

export function closeAll() {
  for (const D of data.values()) {
    clearTimeout(D.retryT);
    clearInterval(D.pinger);
    clearTimeout(D.dog);
    if (D.es) D.es.close();
  }
}

export function restoreCached(s, c) {
  if (!c || !c.snap || !c.snap.host) return;
  const D = entry(s.id);
  Object.assign(D, { snap: c.snap, cpu: c.cpu || [], mem: c.mem || [], dsk: c.dsk || [], rxRaw: c.rxRaw || [], hist: c.hist || [] });
  const mx = Math.max(1, ...D.rxRaw);
  D.rx = D.rxRaw.map(v => (v / mx) * 100);
  const L = liveOf(s.id);
  L.at = c.at || 0;
  L.latency = c.latency;
  L.tick++;
}

function revive() {
  if (document.hidden || !app.unlocked) return;
  for (const s of app.vault.servers) {
    const L = app.live[s.id];
    const D = data.get(s.id);
    if (L && D && D.unseen) {
      D.unseen = false;
      L.tick++;
    }
    const stale = L && L.state === "live" && Date.now() - (L.at || 0) > 20000;
    const down = L && (L.state === "error" || L.state === "closed") && !FATAL.includes(L.error);
    if (!L || stale || down) {
      entry(s.id).tries = 0;
      connect(s);
    }
  }
}

document.addEventListener("visibilitychange", revive);
addEventListener("orbit:resume", revive);
