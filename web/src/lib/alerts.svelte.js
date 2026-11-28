import { app, data, liveOf } from "./store.svelte.js";
import { errText, t } from "./i18n.svelte.js";
import { cachePut, saveQuietly } from "./crypto.js";
import { pctOf } from "./util.js";
import { relook, watchedLabel, watchedOf } from "./watched.js";
import { alertFired, extraAlerts, serverChanged } from "#mode";

const limitOf = x => x.crit || x.limit || x.max || 95;

const BASE = { cpu: 90, mem: 90, disk: 90, temp: 10 };

const itemKey = (k, item) => k + ":" + item;

export function ruleOf(s, k, item, usual = true) {
  const all = s.alert || {};
  const own = (item != null && all.items && all.items[itemKey(k, item)]) || {};
  const kind = all[k] || {};
  const base = (app.vault.prefs || {}).alert || {};
  return {
    on: own.on != null ? own.on : kind.on === false ? false : usual,
    v: own.v != null ? own.v : kind.v != null ? kind.v : base[k] != null ? base[k] : BASE[k],
  };
}

export function setRule(s, k, change, item) {
  const cur = s.alert || {};
  if (item == null) s.alert = { ...cur, [k]: { ...(cur[k] || {}), ...change } };
  else {
    const items = cur.items || {};
    const key = itemKey(k, item);
    s.alert = { ...cur, items: { ...items, [key]: { ...(items[key] || {}), ...change } } };
  }
  saveQuietly();
  serverChanged(s);
  relook(s);
}

const cut = key => [key.slice(0, key.indexOf(":")), key.slice(key.indexOf(":") + 1)];

export function goneOf(s, kind, have) {
  return watchedOf(s)
    .map(cut)
    .filter(([k, item]) => k === kind && !have.has(item))
    .map(([, item]) => item);
}

const SEEN_EVERY = 20000;
const UNSEEN = 90000;
const REFUSED = ["key_refused", "wrong_password", "password_off", "needs_code", "host_key_changed", "bad_key"];

export function downOf(s) {
  const L = app.live[s.id];
  if (!L || L.state !== "error") return null;
  L.tick;
  if (REFUSED.includes(L.error)) return L.error;
  const D = data.get(s.id);
  return ["unreachable", "timeout", "refused"].includes(L.error) && D && D.tries >= 3 ? "unreachable" : null;
}

export function alertsOf(s) {
  const L = app.live[s.id];
  const out = [];
  if (!L) return out;
  L.tick;
  const R = (k, item, usual) => ruleOf(s, k, item, usual);
  const gone = downOf(s);
  if (gone) {
    out.push({ k: "off", level: "down", text: gone === "unreachable" ? t("o.offline") : errText(gone, s) });
    return out;
  }
  const D = data.get(s.id);
  const d = D && D.snap;
  if (!d || L.state !== "live") return out;
  const last = D.hist.slice(-5);
  if (R("cpu").on && last.length === 5 && last.every(b => b.cpu >= R("cpu").v)) out.push({ k: "cpu", level: "warn", text: t("alert.cpu", { pct: R("cpu").v, min: 5 }) });
  if (R("mem").on && pctOf(d.mem.used, d.mem.total) >= R("mem").v) out.push({ k: "mem", level: "warn", text: t("alert.mem", { pct: R("mem").v }) });
  d.storage.fs
    .filter(f => R("disk", f.mount, !f.network).on && f.size > 0 && pctOf(f.used, f.size) >= R("disk", f.mount, !f.network).v)
    .slice(0, 2)
    .forEach(f => out.push({ k: "fs:" + f.mount, level: "warn", text: t("alert.disk", { pct: Math.round(pctOf(f.used, f.size)), path: f.mount }) }));
  (d.storage.zfs ? d.storage.zfs.pools : [])
    .filter(p => R("pool").on && p.health !== "ONLINE")
    .forEach(p => out.push({ k: "pool:" + p.name, level: "warn", text: t("degraded", { name: p.name }) }));
  const usual = new Set(d.sensors.temps.map(x => x.id));
  (d.sensors.all_temps && d.sensors.all_temps.length ? d.sensors.all_temps : d.sensors.temps)
    .map(x => ({ x, gap: limitOf(x) - x.c, rule: R("temp", x.id, usual.has(x.id)) }))
    .filter(h => h.rule.on && h.gap <= h.rule.v)
    .sort((a, b) => a.gap - b.gap)
    .slice(0, 2)
    .forEach(h => out.push({ k: "temp:" + h.x.id, level: h.gap <= 0 ? "down" : "warn", text: t("alert.temp", { name: h.x.label, n: Math.max(0, Math.round(h.gap)) }) }));
  d.net.ifaces
    .filter(f => R("iface", f.name, false).on && f.state !== "up")
    .slice(0, 2)
    .forEach(f => out.push({ k: "if:" + f.name, level: "warn", text: t("alert.iface", { name: f.name }) }));
  (d.containers || [])
    .filter(c => R("ctn", c.name, false).on && c.state !== "running")
    .slice(0, 2)
    .forEach(c => out.push({ k: "ctn:" + c.name, level: "warn", text: t("alert.ctn", { name: c.name }) }));
  const seen = d.seen || {};
  watchedOf(s)
    .filter(k => seen[k] === false)
    .map(cut)
    .forEach(([kind, item]) => out.push({ k: kind + ":" + item, level: "warn", text: t("alert." + kind, { name: watchedLabel(kind, item) }) }));
  const failed = d.services ? d.services.failed.filter(u => R("svc", u.unit).on) : [];
  if (failed.length) {
    const units = failed.map(u => u.unit.replace(/\.service$/, ""));
    out.push({ k: "svc", level: "warn", text: `${t("nfailed", { n: units.length })} · ${units.slice(0, 3).join(", ")}${units.length > 3 ? " …" : ""}` });
  }
  out.push(...extraAlerts(s));
  return out;
}

export function statusOf(s) {
  const L = app.live[s.id];
  if (!L) return "idle";
  if (downOf(s)) return "down";
  if (L.state !== "live") return "idle";
  const a = alertsOf(s);
  return a.some(x => x.level === "down") ? "down" : a.length ? "warn" : "ok";
}

const REOPEN = 5 * 60000;
let saveT = 0;

export function saveLog() {
  clearTimeout(saveT);
  saveT = setTimeout(() => cachePut("_alerts", $state.snapshot(app.alertLog)).catch(() => {}), 1500);
}

export function logAction(s, text, ok) {
  const at = Date.now();
  app.alertLog.push({ at, end: at, id: s.id, k: "act" + at, name: s.name || s.host, text, level: ok ? "ok" : "down", act: true });
  if (app.alertLog.length > 300) app.alertLog.shift();
  saveLog();
}

export function endAlerts(id) {
  const at = Date.now();
  for (const e of app.alertLog) if (e.id === id && e.end == null) e.end = at;
  saveLog();
}

let cleared = 0;

export const setCleared = at => (cleared = +at || 0);

let gone = [];

export const setGone = list => (gone = Array.isArray(list) ? list : []);

export function dropEntry(e) {
  if (e.end == null) return;
  app.alertLog = app.alertLog.filter(x => !(x.id === e.id && x.k === e.k && x.at === e.at));
  gone.push({ id: e.id, k: e.k, at: e.at, end: e.end });
  if (gone.length > 300) gone.shift();
  cachePut("_gone", gone).catch(() => {});
  saveLog();
}

export function clearLog() {
  cleared = Date.now();
  cachePut("_cleared", cleared).catch(() => {});
  app.alertLog = app.alertLog.filter(e => e.end == null || e.act);
  saveLog();
}

export function clearActions() {
  app.alertLog = app.alertLog.filter(e => !e.act);
  saveLog();
}

export function noteAlerts(s) {
  const D = data.get(s.id);
  const L = app.live[s.id];
  if (!D || !L) return;
  const now = alertsOf(s);
  const first = !D.alertKeys;
  const at = Date.now();
  let changed = false;
  for (const a of now) {
    const mine = app.alertLog.filter(e => e.id === s.id && e.k === a.k);
    const open = mine.find(e => e.end == null);
    if (open) {
      if (at - (open.seen || open.at) > SEEN_EVERY) {
        open.seen = at;
        changed = true;
      }
      if (open.text !== a.text || open.level !== a.level) {
        open.text = a.text;
        open.level = a.level;
        changed = true;
      }
      continue;
    }
    const recent = mine[mine.length - 1];
    if (recent && at - recent.end < REOPEN) {
      recent.end = null;
      recent.text = a.text;
      recent.level = a.level;
    } else {
      app.alertLog.push({ at, end: null, id: s.id, k: a.k, name: s.name || s.host, text: a.text, level: a.level });
      if (app.alertLog.length > 300) app.alertLog.shift();
      if (!first) alertFired(s, a);
    }
    changed = true;
  }
  const live = L.state === "live";
  for (const e of app.alertLog) {
    if (e.id !== s.id || e.end != null || now.some(a => a.k === e.k)) continue;
    if (!live) continue;
    const seen = e.seen || e.at;
    e.end = at - seen > UNSEEN ? seen : at;
    changed = true;
  }
  D.alertKeys = new Set(now.map(a => a.k));
  if (changed) saveLog();
}

export const forgotten = ev => ev.end != null && (ev.end <= cleared || gone.some(g => g.id === ev.id && g.k === ev.k && ev.at <= g.end && ev.end >= g.at));
