import { app, TAB } from "./store.svelte.js";
import { cacheGet, loadVault } from "./crypto.js";
import { connect, restoreCached } from "./conn.js";
import { setLang, loc } from "./i18n.svelte.js";
import { setCleared, setGone } from "./alerts.svelte.js";
import { afterUnlock } from "#mode";

const sysDark = matchMedia("(prefers-color-scheme: dark)");

export function applyTheme(pref, animate) {
  const want = pref === "light" || pref === "dark" ? pref : sysDark.matches ? "dark" : "light";
  if (window.OrbitAccent.getTheme() === want) return;
  if (animate && !window.OrbitMotion.prefersReducedMotion()) {
    const h = document.documentElement;
    h.classList.add("m-theme-transition");
    setTimeout(() => h.classList.remove("m-theme-transition"), 420);
  }
  window.OrbitAccent.setTheme(want);
}

sysDark.addEventListener("change", () => {
  const p = app.vault.prefs || {};
  if (!p.theme || p.theme === "auto") applyTheme("auto", true);
});

function applyPrefs() {
  const p = app.vault.prefs || {};
  if (p.accent) window.OrbitAccent.apply(p.accent);
  applyTheme(p.theme || "auto");
  window.OrbitMotion.setReducedMotion(p.motion === "reduce");
  if (p.lang && p.lang !== loc.I.lang) setLang(p.lang);
}

export function themeAtBoot() {
  let cached = null;
  try {
    cached = localStorage.getItem("orbit.theme");
  } catch (e) {}
  if (!cached && !new URLSearchParams(location.search).get("theme")) applyTheme("auto");
}

export async function unlocked(me, given) {
  await loadVault(given);
  performance.mark("orbit:vault");
  await Promise.all(app.vault.servers.map(async s => restoreCached(s, await cacheGet(s.id))));
  app.alertLog = ((await cacheGet("_alerts")) || []).map(e => (e.end === undefined ? { ...e, end: e.at } : e));
  setCleared(await cacheGet("_cleared"));
  setGone(await cacheGet("_gone"));
  applyPrefs();
  app.me = me;
  app.unlocked = true;
  performance.mark("orbit:unlocked");
  app.vault.servers.forEach(s => connect(s, true));
  afterUnlock();
}

addEventListener("pagehide", () => {
  if (!app.unlocked) return;
  fetch("/api/leave", {
    method: "POST",
    keepalive: true,
    credentials: "same-origin",
    headers: { "content-type": "application/json" },
    body: JSON.stringify({ tab: TAB }),
  });
});
