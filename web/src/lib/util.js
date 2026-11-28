export const enc = s => new TextEncoder().encode(s);
export const dec = b => new TextDecoder().decode(b);

export function b64u(buf) {
  const a = new Uint8Array(buf);
  let bin = "";
  for (let i = 0; i < a.length; i += 8192) bin += String.fromCharCode.apply(null, a.subarray(i, i + 8192));
  return btoa(bin).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

export const unb64u = s => Uint8Array.from(atob(s.replace(/-/g, "+").replace(/_/g, "/")), c => c.charCodeAt(0));
export const pctOf = (a, b) => (b ? (a / b) * 100 : 0);
export const clamp = (v, lo, hi) => Math.max(lo, Math.min(hi, v));
export const shq = v => "'" + String(v).replace(/'/g, `'"'"'`) + "'";
export const randomId = () => "s" + b64u(crypto.getRandomValues(new Uint8Array(9))).replace(/[^a-zA-Z0-9]/g, "x");
export const cssVar = name => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
export const isMobile = () => matchMedia("(max-width: 700px)").matches;

export function hex(color) {
  const cv = document.createElement("canvas");
  cv.width = cv.height = 1;
  const g = cv.getContext("2d");
  g.fillStyle = color;
  g.fillRect(0, 0, 1, 1);
  const d = g.getImageData(0, 0, 1, 1).data;
  return "#" + [d[0], d[1], d[2]].map(v => v.toString(16).padStart(2, "0")).join("");
}

export async function api(path, body, method) {
  const r = await fetch("/api" + path, {
    method: method || (body ? "POST" : "GET"),
    headers: body ? { "content-type": "application/json" } : {},
    body: body ? JSON.stringify(body) : undefined,
    credentials: "same-origin",
  });
  const j = await r.json().catch(() => ({}));
  if (!r.ok) throw new Error(j.error || "error");
  return j;
}

export async function apiLines(path, body, onLine, signal) {
  const r = await fetch("/api" + path, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body), credentials: "same-origin", signal });
  if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || "error");
  const reader = r.body.getReader();
  const text = new TextDecoder();
  let rest = "";
  for (;;) {
    const { value, done } = await reader.read();
    rest += text.decode(value || new Uint8Array(), { stream: !done });
    const parts = rest.split("\n");
    rest = parts.pop();
    for (const line of parts) if (line) onLine(JSON.parse(line));
    if (done) break;
  }
}

const loaded = {};
export function loadAsset(src) {
  if (loaded[src]) return loaded[src];
  loaded[src] = new Promise((res, rej) => {
    const el = /\.css$/.test(src.split("?")[0])
      ? Object.assign(document.createElement("link"), { rel: "stylesheet", href: src })
      : Object.assign(document.createElement("script"), { src });
    el.onload = res;
    el.onerror = rej;
    document.head.appendChild(el);
  });
  return loaded[src];
}
