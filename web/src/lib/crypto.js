import { api, b64u, dec, enc, unb64u } from "./util.js";
import { app, keys } from "./store.svelte.js";

export async function prfSalt() {
  return new Uint8Array(await crypto.subtle.digest("SHA-256", enc("orbit vault key v1")));
}

export async function deriveKey(prf, uid, label = "orbit-vault") {
  const base = await crypto.subtle.importKey("raw", prf, "HKDF", false, ["deriveKey"]);
  return crypto.subtle.deriveKey(
    { name: "HKDF", hash: "SHA-256", salt: enc(label), info: enc(uid) },
    base,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt", "decrypt"],
  );
}

const PURPOSE = {
  "/connect": "orbit connect v1",
  "/act": "orbit act v1",
};

export const sealsFor = more => Object.assign(PURPOSE, more);

export async function seal(obj, purpose = PURPOSE["/connect"]) {
  if (!Object.values(PURPOSE).includes(purpose)) throw new Error("bad_seal_purpose");
  const gw = unb64u(keys.boxKey);
  const pub = await crypto.subtle.importKey("raw", gw, { name: "ECDH", namedCurve: "P-256" }, false, []);
  const eph = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, false, ["deriveBits"]);
  const epk = new Uint8Array(await crypto.subtle.exportKey("raw", eph.publicKey));
  const bits = await crypto.subtle.deriveBits({ name: "ECDH", public: pub }, eph.privateKey, 256);
  const salt = new Uint8Array(epk.length + gw.length);
  salt.set(epk);
  salt.set(gw, epk.length);
  const base = await crypto.subtle.importKey("raw", bits, "HKDF", false, ["deriveKey"]);
  const key = await crypto.subtle.deriveKey(
    { name: "HKDF", hash: "SHA-256", salt, info: enc(purpose) },
    base,
    { name: "AES-GCM", length: 256 },
    false,
    ["encrypt"],
  );
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: enc(keys.userId) }, key, enc(JSON.stringify(obj)));
  return { epk: b64u(epk), iv: b64u(iv), ct: b64u(ct) };
}

export async function sealedPost(path, obj) {
  const purpose = Object.hasOwn(PURPOSE, path) ? PURPOSE[path] : null;
  if (!purpose) throw new Error("bad_seal_purpose");
  try {
    return await api(path, await seal(obj, purpose));
  } catch (e) {
    if (e.message !== "bad_seal") throw e;
    keys.boxKey = (await api("/me")).boxKey;
    return api(path, await seal(obj, purpose));
  }
}

export const sealedConnect = obj => sealedPost("/connect", obj);

export async function sealedAct(s, path, body) {
  const entry = { host: s.host, port: +s.port || 22, user: s.user, key: s.key, pin: s.pin || null, interval_ms: s.interval == null ? 2000 : s.interval };
  const send = async () => api(path, { ...body, fw: { ...(body.fw || {}), entry: await seal(entry, PURPOSE["/act"]) } });
  try {
    return await send();
  } catch (e) {
    if (e.message !== "bad_seal") throw e;
    keys.boxKey = (await api("/me")).boxKey;
    return send();
  }
}

export async function openBlob(blob) {
  const raw = unb64u(blob);
  const plain = await crypto.subtle.decrypt({ name: "AES-GCM", iv: raw.slice(0, 12), additionalData: enc(keys.userId) }, keys.vault, raw.slice(12));
  return JSON.parse(dec(plain));
}

export async function readVault(given) {
  const v = given || (await api("/vault"));
  const next = v.blob ? await openBlob(v.blob) : { servers: [] };
  next.servers = next.servers || [];
  next.prefs = next.prefs || {};
  return { gen: v.gen || 0, vault: next };
}

export async function loadVault(given) {
  const { gen, vault } = await readVault(given);
  keys.gen = gen;
  app.vault = vault;
}

let onStale = () => location.reload();
export const whenStale = fn => (onStale = fn);

async function writeVault() {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const plain = enc(JSON.stringify(app.vault));
  const gen = keys.gen;
  const ct = new Uint8Array(await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: enc(keys.userId) }, keys.vault, plain));
  const out = new Uint8Array(12 + ct.length);
  out.set(iv);
  out.set(ct, 12);
  try {
    keys.gen = (await api("/vault", { blob: b64u(out), gen }, "PUT")).gen;
  } catch (e) {
    if (e.message === "stale") onStale();
    throw e;
  }
}

let saving = Promise.resolve();
export function saveVault() {
  const run = saving.then(writeVault, writeVault);
  saving = run.catch(() => {});
  return run;
}

export const saved = () => saving;

export const saveQuietly = () => saveVault().catch(() => {});

export const store = mode =>
  new Promise((res, rej) => {
    const r = indexedDB.open("orbit", 1);
    r.onupgradeneeded = () => r.result.createObjectStore("snap");
    r.onsuccess = () => res(r.result.transaction("snap", mode).objectStore("snap"));
    r.onerror = () => rej(r.error);
  });

export const idb = req =>
  new Promise((res, rej) => {
    req.onsuccess = () => res(req.result);
    req.onerror = () => rej(req.error);
  });

export async function cachePut(id, obj) {
  if (!keys.cache) return;
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: enc(keys.userId + ":" + id) }, keys.cache, enc(JSON.stringify(obj)));
  await idb((await store("readwrite")).put({ iv, ct }, id));
}

export async function cacheGet(id) {
  try {
    const rec = await idb((await store("readonly")).get(id));
    if (!rec) return null;
    return JSON.parse(dec(await crypto.subtle.decrypt({ name: "AES-GCM", iv: rec.iv, additionalData: enc(keys.userId + ":" + id) }, keys.cache, rec.ct)));
  } catch (e) {
    return null;
  }
}

async function quiet(run) {
  try {
    return await run();
  } catch (e) {
    return null;
  }
}

export const cacheDel = id => quiet(async () => idb((await store("readwrite")).delete(id)));
export const cacheClear = () => quiet(async () => idb((await store("readwrite")).clear()));
export const keepKeys = () => quiet(async () => idb((await store("readwrite")).put({ vaultKey: keys.vault, cacheKey: keys.cache, userId: keys.userId }, "_keys")));
export const savedKeys = () => quiet(async () => idb((await store("readonly")).get("_keys")));
export const dropKeys = () => cacheDel("_keys");
