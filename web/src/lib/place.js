import { app, data } from "./store.svelte.js";
import { saveQuietly } from "./crypto.js";
import { statusOf } from "./alerts.svelte.js";

export const GM = [];

export function syncMarkers() {
  GM.length = 0;
  const seen = {};
  for (const s of app.vault.servers) {
    if (!s.loc) continue;
    const n = (seen[s.loc.city] = (seen[s.loc.city] || 0) + 1);
    const r = n > 1 ? 0.9 : 0;
    const a = n * 2.4;
    const st = statusOf(s);
    GM.push({ id: s.id, city: s.loc.city, lat: s.loc.lat + r * Math.sin(a), lon: s.loc.lon + r * Math.cos(a), status: st === "idle" ? "ok" : st });
  }
}

export function cityLookup(name) {
  const k = name.trim().toLowerCase();
  if (!k || !window.CITIES) return null;
  for (const [n, v] of Object.entries(window.CITIES)) if (n.toLowerCase() === k) return { city: n, lat: v[0], lon: v[1], src: "user" };
  for (const v of Object.values(window.COLOS)) if (v[2].toLowerCase() === k) return { city: v[2], lat: v[0], lon: v[1], src: "user" };
  return null;
}

export const cityNames = () => !window.CITIES ? [] : [...new Set([...Object.keys(window.CITIES), ...Object.values(window.COLOS).map(v => v[2])])].sort();

export const needsLocate = s => !s.loc || (s.loc.src !== "user" && s.loc.v !== 2);

export function locate(s) {
  if (!needsLocate(s) || !window.COLOS) return;
  const d = data.get(s.id).snap;
  const w = d.where;
  const c = w && window.COLOS[w.colo];
  const n = w && w.loc && window.COUNTRIES[w.loc];
  const tz = d.host.timezone;
  const z = tz && !/^(Etc\/|UTC$|GMT)/.test(tz) && window.ZONES[tz];
  let loc = null;
  if (c && (!w.loc || c[3] === w.loc)) loc = { city: c[2], lat: c[0], lon: c[1], src: "cf", v: 2 };
  else if (n) loc = { city: n[2], lat: n[0], lon: n[1], src: "cf", v: 2 };
  else if (z && !s.loc) loc = { city: tz.split("/").pop().replace(/_/g, " "), lat: z[0], lon: z[1], src: "tz" };
  if (!loc || (s.loc && s.loc.city === loc.city && s.loc.v === loc.v)) return;
  s.loc = loc;
  app.focus = s.id;
  saveQuietly();
}

export function regionOf(loc) {
  const { lat, lon } = loc;
  if (lon < -30) return lat > 13 ? "r.na" : "r.sa";
  if (lat < -10 && lon >= 110) return "r.oc";
  if (lon >= 34 && lon < 62 && lat >= 12 && lat < 42) return "r.me";
  if (lon < 62 && lat < 35) return "r.af";
  if (lon < 45) return "r.eu";
  return "r.apac";
}
