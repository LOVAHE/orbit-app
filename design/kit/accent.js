(function () {
  const PRESETS = [
    { id: "graphite", name: "Graphite", h: 260, c: 0 },
    { id: "blue", name: "Blue", h: 252, c: 0.12 },
    { id: "indigo", name: "Indigo", h: 278, c: 0.12 },
    { id: "violet", name: "Violet", h: 305, c: 0.11 },
    { id: "teal", name: "Teal", h: 195, c: 0.09 },
    { id: "orange", name: "Orange", h: 52, c: 0.19, l: 0.7, ld: 0.78 },
    { id: "amber", name: "Amber", h: 88, c: 0.18, l: 0.82, ld: 0.86 },
    { id: "lime", name: "Lime", h: 128, c: 0.24, l: 0.82, ld: 0.88 },
    { id: "cyan", name: "Cyan", h: 205, c: 0.15, l: 0.74, ld: 0.82 },
    { id: "pink", name: "Pink", h: 355, c: 0.22, l: 0.66, ld: 0.76 },
    { id: "red", name: "Red", h: 25, c: 0.21, l: 0.6, ld: 0.72 },
  ];
  let currentId = "blue";

  function apply(accent) {
    const p = PRESETS.find(x => x.id === accent) || PRESETS[1];
    const h = p.h, c = p.c;
    currentId = p.id;
    const root = document.documentElement.style;
    root.setProperty("--accent-h", h.toFixed(1));
    root.setProperty("--accent-c", c.toFixed(3));
    if (p.l) { root.setProperty("--accent-ll", p.l); root.setProperty("--accent-ld", p.ld); } else { root.removeProperty("--accent-ll"); root.removeProperty("--accent-ld"); }
    if (p.l && p.l >= 0.62) root.setProperty("--accent-on", "oklch(0.18 0.02 " + h + ")"); else root.removeProperty("--accent-on");
    try { localStorage.setItem("orbit.accent", currentId); } catch (e) {}
    document.dispatchEvent(new CustomEvent("orbit:accent", { detail: { id: currentId, h, c, theme: getTheme() } }));
  }

  function setTheme(t) {
    document.documentElement.dataset.theme = t;
    try { localStorage.setItem("orbit.theme", t); } catch (e) {}
    document.dispatchEvent(new CustomEvent("orbit:accent", { detail: { id: currentId, theme: t } }));
  }

  function getAccent() { return currentId; }
  function getTheme() { return document.documentElement.dataset.theme || "light"; }

  const q = new URLSearchParams(location.search);
  let saved = null, theme = null;
  try { saved = localStorage.getItem("orbit.accent"); theme = localStorage.getItem("orbit.theme"); } catch (e) {}
  if (q.get("theme") || theme) document.documentElement.dataset.theme = q.get("theme") || theme;
  apply(q.get("accent") || saved || "blue");

  window.OrbitAccent = { PRESETS, apply, setTheme, getAccent, getTheme };
  window.cssVar = name => getComputedStyle(document.documentElement).getPropertyValue(name).trim();
})();
