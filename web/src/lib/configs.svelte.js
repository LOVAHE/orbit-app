import { api, b64u, dec, enc, unb64u } from "./util.js";
import { cacheDel, cacheGet, cachePut, idb, saveVault, store } from "./crypto.js";
import { app, keys } from "./store.svelte.js";
import { saveFile } from "./shell.js";

const HASH = /^[0-9a-f]{20}$/;
const recOf = id => "cfg:" + id;
const clone = x => JSON.parse(JSON.stringify(x));

export const hist = $state({});
export const texts = $state({});

export const cfgOf = server => server.cfg || { paths: [] };

export const stateOf = h => (HASH.test(h) ? "ok" : h);

export async function dropOrphans() {
  try {
    const keys = await idb((await store("readonly")).getAllKeys());
    const live = new Set(app.vault.servers.map(s => recOf(s.id)));
    for (const k of keys) if (typeof k === "string" && k.startsWith("cfg:") && !live.has(k)) await cacheDel(k);
  } catch (e) {}
}

const rowOf = ([path, state, size, mode, owner, mtime, flags, src]) => ({ path, state, size, mode, owner, mtime, link: flags.includes("l"), user: flags.includes("u"), known: flags.includes("k"), src });

export async function listTree(server) {
  const r = await api("/view", { id: server.id, kind: "configs", a: cfgOf(server).paths.join("\n") });
  return { files: (r.files || []).map(rowOf), locked: r.locked || [], more: !!r.more, bound: r.bound || 0 };
}

export async function listRoot(server, dir) {
  const r = await api("/view", { id: server.id, kind: "configs.rootdir", a: dir });
  return { state: r.state || "failed", files: (r.files || []).map(rowOf), more: !!r.more, bound: r.bound || 0, via: r.via || "" };
}

export const groupsOpen = {};

async function writeCfg(server, next) {
  const before = server.cfg ? clone(server.cfg) : undefined;
  server.cfg = next;
  try {
    await saveVault();
  } catch (e) {
    server.cfg = before;
    throw e;
  }
}

export const setPaths = (server, paths) => writeCfg(server, { ...clone(cfgOf(server)), paths });

const newId = () => "f" + b64u(crypto.getRandomValues(new Uint8Array(12))).replace(/[^a-zA-Z0-9]/g, "x");

const fileIdOf = (server, path) => {
  const f = cfgOf(server).f || {};
  return Object.keys(f).find(k => f[k] === path) || null;
};

async function idsFor(server, paths) {
  const c = clone(cfgOf(server));
  const f = c.f || {};
  const out = {};
  let added = false;
  for (const p of paths) {
    let id = Object.keys(f).find(k => f[k] === p);
    if (!id) {
      id = newId();
      f[id] = p;
      added = true;
    }
    out[p] = id;
  }
  if (added) await writeCfg(server, { ...c, paths: c.paths || [], f });
  return out;
}

const runs = new Map();
function serial(id, job) {
  const run = (runs.get(id) || Promise.resolve()).then(job, job);
  runs.set(id, run.catch(() => {}));
  return run;
}

const trim = list => {
  let kept = false;
  return list.filter(v => v.k || (!kept && (kept = true)));
};

async function migrate(server, legacy) {
  const c = cfgOf(server);
  const found = [];
  for (const s of c.s || []) {
    for (const e of s.f || []) {
      const b = HASH.test(e[1]) && legacy[e[1]];
      const path = (c.p || [])[e[0]];
      if (b && typeof b.t === "string" && path) found.push({ path, at: s.at, src: s.one ? "save" : "hand", h: e[1], mt: e[2] || 0, n: e[3] || 0, m: b.m || "", t: b.t });
    }
  }
  const files = {};
  if (!found.length) return { v: 2, files };
  const ids = await idsFor(server, [...new Set(found.map(x => x.path))]);
  for (const x of found) {
    const list = (files[ids[x.path]] ||= []);
    if (list.some(v => v.h === x.h)) continue;
    list.unshift({ at: x.at, src: x.src, h: x.h, n: x.n, m: x.m, mt: x.mt, t: x.t, k: 1 });
  }
  return { v: 2, files };
}

async function device(server) {
  const raw = (await cacheGet(recOf(server.id))) || {};
  if (raw.v === 2) return raw;
  const next = await migrate(server, raw);
  await cachePut(recOf(server.id), next);
  return next;
}

const adOf = (server, fid, what) => enc(`${keys.userId}:orbit cfgver ${what} v1:${server.id}:${fid}`);

async function sealBytes(bytes, ad) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: ad }, keys.vault, bytes));
  const out = new Uint8Array(12 + ct.length);
  out.set(iv);
  out.set(ct, 12);
  return b64u(out);
}

async function openBytes(text, ad) {
  const raw = unb64u(text);
  return new Uint8Array(await crypto.subtle.decrypt({ name: "AES-GCM", iv: raw.slice(0, 12), additionalData: ad }, keys.vault, raw.slice(12)));
}

const flow = (bytes, stream) => new Response(new Blob([bytes]).stream().pipeThrough(stream)).arrayBuffer();

async function squeeze(text) {
  const raw = enc(text);
  let body = raw;
  let flag = 0;
  if (typeof CompressionStream === "function") {
    try {
      const z = new Uint8Array(await flow(raw, new CompressionStream("gzip")));
      if (z.length < raw.length) [body, flag] = [z, 1];
    } catch (e) {}
  }
  const out = new Uint8Array(body.length + 1);
  out[0] = flag;
  out.set(body, 1);
  return out;
}

async function unsqueeze(bytes) {
  if (bytes[0] === 1) return dec(await flow(bytes.subarray(1), new DecompressionStream("gzip")));
  if (bytes[0] === 0) return dec(bytes.subarray(1));
  throw new Error("bad_blob");
}

async function collect(server, dev) {
  let r = null;
  let error = "";
  try {
    r = await api("/versions/list", { id: server.id });
  } catch (e) {
    error = e.message;
  }
  const files = {};
  for (const [fid, list] of Object.entries(dev.files)) {
    files[fid] = list.map(({ t, ...v }) => ({ ...v, dev: true }));
    for (const v of list) texts[`${fid}:${v.at}`] = v.t;
  }
  for (const [fid, rows] of Object.entries((r && r.list) || {})) {
    const out = (files[fid] ||= []);
    for (const [at, size, meta] of rows) {
      const hit = out.find(v => v.at === at);
      if (hit) {
        Object.assign(hit, { gw: true, size });
        continue;
      }
      try {
        const m = JSON.parse(dec(await openBytes(meta, adOf(server, fid, "meta"))));
        out.push({ at, src: m.s, h: m.h, n: m.n, m: m.m, mt: m.mt, size, gw: true });
      } catch (e) {}
    }
  }
  for (const [fid, list] of Object.entries(files)) files[fid] = list.filter(v => v.gw || !list.some(g => g.gw && g.h === v.h)).sort((a, b) => b.at - a.at);
  const prev = hist[server.id];
  hist[server.id] = { ready: true, error, lim: r ? { plan: r.plan, files: r.files, keep: r.keep, bytes: r.bytes, scope: r.scope } : prev ? prev.lim : null, used: r ? r.used : prev ? prev.used : null, refused: prev ? prev.refused : "", files };
  return hist[server.id];
}

export const loadHistory = server => serial(server.id, async () => collect(server, await device(server)));

export const versionsOf = (server, path) => {
  const h = hist[server.id];
  const fid = fileIdOf(server, path);
  return { fid, list: (h && fid && h.files[fid]) || [] };
};

export function fullOf(h) {
  if (!h || !h.lim || !h.lim.files || !h.used) return "";
  if (h.used.files >= h.lim.files) return "files";
  if (h.refused === "space" || h.used.bytes >= h.lim.bytes) return "space";
  return h.refused;
}

export async function record(server, items, src, at = Date.now()) {
  const list = items.filter(x => x && typeof x.text === "string" && HASH.test(x.hash || ""));
  if (!list.length) return 0;
  const ids = await idsFor(server, list.map(x => x.path));
  return serial(server.id, async () => {
    const dev = await device(server);
    const h = hist[server.id] && hist[server.id].ready ? hist[server.id] : await collect(server, dev);
    let refused = "";
    let n = 0;
    for (const x of list) {
      const fid = ids[x.path];
      const had = h.files[fid] || [];
      if (had.length && had[0].h === x.hash) continue;
      const v = { at, src, h: x.hash, n: x.size || enc(x.text).length, m: x.mode || "", mt: x.mtime || 0 };
      const fresh = !had.some(y => y.gw);
      if (h.lim && h.lim.files > 0 && refused !== "space" && !(fresh && refused === "files")) {
        try {
          const meta = await sealBytes(enc(JSON.stringify({ s: v.src, h: v.h, n: v.n, m: v.m, mt: v.mt })), adOf(server, fid, "meta"));
          const blob = await sealBytes(await squeeze(x.text), adOf(server, fid, "body"));
          v.at = (await api("/versions/put", { id: server.id, file: fid, at, meta, blob })).at;
        } catch (e) {
          if (e.message === "history_files") refused = "files";
          else if (e.message === "history_space") refused = "space";
        }
      }
      dev.files[fid] = trim([{ ...v, t: x.text }, ...(dev.files[fid] || [])]);
      n++;
    }
    await cachePut(recOf(server.id), dev);
    (await collect(server, dev)).refused = refused;
    return n;
  });
}

export const keepVersion = (server, file) => record(server, [file], "save");

export async function versionText(server, fid, v) {
  const k = `${fid}:${v.at}`;
  if (typeof texts[k] === "string") return texts[k];
  if (!v.gw) return null;
  const r = await api("/versions/get", { id: server.id, file: fid, at: v.at });
  texts[k] = await unsqueeze(await openBytes(r.blob, adOf(server, fid, "body")));
  return texts[k];
}

export async function dropVersion(server, fid, v) {
  if (v.gw) await api("/versions/delete", { id: server.id, file: fid, at: v.at });
  if (v.dev) {
    await serial(server.id, async () => {
      const dev = await device(server);
      dev.files[fid] = (dev.files[fid] || []).filter(x => x.at !== v.at);
      if (!dev.files[fid].length) delete dev.files[fid];
      await cachePut(recOf(server.id), dev);
    });
  }
  delete texts[`${fid}:${v.at}`];
  await loadHistory(server);
}

export async function dropHistory(id) {
  await api("/versions/delete", { id });
  delete hist[id];
  await cacheDel(recOf(id));
}

const nameOf = path => path.split("/").pop() || "config";

const save = (name, parts, type) => saveFile(new Blob(parts, { type }), name).catch(() => {});

export const downloadFile = (path, text) => save(nameOf(path), [text], "text/plain");
