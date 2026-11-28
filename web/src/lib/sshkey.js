const enc = new TextEncoder();
const u32 = n => new Uint8Array([n >>> 24, (n >>> 16) & 255, (n >>> 8) & 255, n & 255]);

function cat(...parts) {
  const out = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
  let at = 0;
  for (const p of parts) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

const str = b => cat(u32(b.length), b);
const b64 = b => btoa(String.fromCharCode(...b));

export async function newKey(comment) {
  const pair = await crypto.subtle.generateKey({ name: "Ed25519" }, true, ["sign", "verify"]);
  const pub = new Uint8Array(await crypto.subtle.exportKey("raw", pair.publicKey));
  const seed = new Uint8Array(await crypto.subtle.exportKey("pkcs8", pair.privateKey)).slice(-32);
  const kind = enc.encode("ssh-ed25519");
  const blob = cat(str(kind), str(pub));
  const check = crypto.getRandomValues(new Uint8Array(4));
  const inner = cat(check, check, str(kind), str(pub), str(cat(seed, pub)), str(enc.encode(comment)));
  const pad = Uint8Array.from({ length: (8 - (inner.length % 8)) % 8 }, (_, i) => i + 1);
  const body = cat(enc.encode("openssh-key-v1\0"), str(enc.encode("none")), str(enc.encode("none")), str(new Uint8Array(0)), u32(1), str(blob), str(cat(inner, pad)));
  const lines = b64(body).match(/.{1,70}/g).join("\n");
  return { key: `-----BEGIN OPENSSH PRIVATE KEY-----\n${lines}\n-----END OPENSSH PRIVATE KEY-----\n`, pub: `ssh-ed25519 ${b64(blob)} ${comment}` };
}
