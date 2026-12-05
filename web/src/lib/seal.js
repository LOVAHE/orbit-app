import { b64u, enc, unb64u } from "./util.js";

const cat = (...parts) => {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
};

const load = () => import("@noble/post-quantum/ml-kem.js");
let kem = load();
kem.catch(() => {});

export async function sealTo(boxKey, boxPq, userId, purpose, obj) {
  if (!boxKey || !boxPq) throw new Error("bad_seal");
  const { ml_kem768 } = await kem.catch(() => (kem = load()));
  const gw = unb64u(boxKey);
  const pq = unb64u(boxPq);
  const { cipherText: kct, sharedSecret } = ml_kem768.encapsulate(pq);
  const pub = await crypto.subtle.importKey("raw", gw, { name: "ECDH", namedCurve: "P-256" }, false, []);
  const eph = await crypto.subtle.generateKey({ name: "ECDH", namedCurve: "P-256" }, false, ["deriveBits"]);
  const epk = new Uint8Array(await crypto.subtle.exportKey("raw", eph.publicKey));
  const bits = new Uint8Array(await crypto.subtle.deriveBits({ name: "ECDH", public: pub }, eph.privateKey, 256));
  const ikm = cat(bits, sharedSecret);
  bits.fill(0);
  sharedSecret.fill(0);
  const salt = cat(epk, gw, kct, new Uint8Array(await crypto.subtle.digest("SHA-256", pq)));
  const base = await crypto.subtle.importKey("raw", ikm, "HKDF", false, ["deriveKey"]);
  ikm.fill(0);
  const key = await crypto.subtle.deriveKey({ name: "HKDF", hash: "SHA-256", salt, info: enc(purpose) }, base, { name: "AES-GCM", length: 256 }, false, ["encrypt"]);
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const ct = await crypto.subtle.encrypt({ name: "AES-GCM", iv, additionalData: enc(userId) }, key, enc(JSON.stringify(obj)));
  return { v: 2, epk: b64u(epk), kct: b64u(kct), iv: b64u(iv), ct: b64u(ct) };
}
