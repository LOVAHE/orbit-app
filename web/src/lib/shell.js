const host = () => window.OrbitShell || null;

export async function saveFile(blob, name) {
  const s = host();
  if (s && s.save) {
    const r = await fetch("/api/local/blob", {
      method: "POST",
      credentials: "same-origin",
      headers: { "content-type": blob.type || "application/octet-stream", "x-orbit-name": encodeURIComponent(name) },
      body: blob,
    });
    const j = await r.json().catch(() => ({}));
    if (!r.ok || !j.id) throw new Error(j.error || "error");
    s.save(j.id, name);
    return;
  }
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(url), 2000);
}

export async function copyText(text) {
  try {
    if (navigator.clipboard) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch (e) {}
  const s = host();
  if (!s || !s.copy) return false;
  try {
    s.copy(String(text));
    return true;
  } catch (e) {
    return false;
  }
}

export function openLink(url) {
  const s = host();
  let u;
  try {
    u = new URL(url, location.href);
  } catch (e) {
    return false;
  }
  if (!s || !s.open || u.origin === location.origin || !/^https?:$/.test(u.protocol)) return false;
  s.open(u.href);
  return true;
}

addEventListener("click", e => {
  if (e.defaultPrevented || !host()) return;
  const a = e.target && e.target.closest ? e.target.closest("a[href]") : null;
  if (a && openLink(a.href)) e.preventDefault();
});

const BUZZ = { tick: 4, ok: 12, warn: [16, 60, 16] };

export function haptic(kind = "tick") {
  const s = host();
  try {
    if (s && s.haptic) s.haptic(kind);
    else if (navigator.vibrate) navigator.vibrate(BUZZ[kind] || BUZZ.tick);
  } catch (e) {}
}

const backs = [];
let base = () => false;

export const setBack = fn => (base = fn);

export function onBack(fn) {
  backs.push(fn);
  return () => {
    const i = backs.lastIndexOf(fn);
    if (i >= 0) backs.splice(i, 1);
  };
}

window.OrbitPage = {
  back() {
    const top = backs.pop();
    if (top) {
      top();
      return true;
    }
    return !!base();
  },
};
