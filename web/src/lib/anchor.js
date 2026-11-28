import { tick } from "svelte";

const GAP = 6;
const EDGE = 8;
const ROOM = 200;
const wideQ = matchMedia("(min-width: 701px)");
const reduced = () => document.documentElement.dataset.motion === "reduce" || (window.OrbitMotion && window.OrbitMotion.prefersReducedMotion());

export const onScreen = el => {
  if (!el || !el.isConnected) return false;
  const r = el.getBoundingClientRect();
  return r.width > 0 && r.height > 0 && r.bottom > 0 && r.right > 0 && r.top < innerHeight && r.left < document.documentElement.clientWidth;
};

export function placeAt(panel, anchor, { align = "end", up = false, minWidth = 0 } = {}) {
  const r = anchor.getBoundingClientRect();
  const vw = document.documentElement.clientWidth;
  const vh = innerHeight;
  const w = Math.min(Math.max(panel.offsetWidth, minWidth), vw - EDGE * 2);
  const natural = panel.scrollHeight;
  const inside = x => x >= EDGE && x + w <= vw - EDGE;
  const end = r.right - w;
  const start = r.left;
  const [a, b] = align === "end" ? [end, start] : [start, end];
  const x = inside(a) ? a : inside(b) ? b : Math.max(EDGE, Math.min(a, vw - EDGE - w));
  const below = vh - r.bottom - GAP - EDGE;
  const above = r.top - GAP - EDGE;
  if (up && below < Math.min(natural, ROOM) && above > below) {
    const h = Math.min(natural, above);
    return { x, y: r.top - GAP - h, h, w, up: true };
  }
  return { x, y: r.bottom + GAP, h: Math.max(0, below), w, up: false };
}

export const focusables = root => [...root.querySelectorAll('button, [href], input, select, textarea, [tabindex]:not([tabindex="-1"])')].filter(el => !el.disabled && el.getClientRects().length > 0 && getComputedStyle(el).visibility !== "hidden");

export function trapTab(e, root) {
  if (e.key !== "Tab") return;
  const list = focusables(root);
  if (!list.length) {
    e.preventDefault();
    return;
  }
  const first = list[0];
  const last = list[list.length - 1];
  const at = document.activeElement;
  if (!root.contains(at) || at === root) {
    e.preventDefault();
    (e.shiftKey ? last : first).focus();
  } else if (e.shiftKey && at === first) {
    e.preventDefault();
    last.focus();
  } else if (!e.shiftKey && at === last) {
    e.preventDefault();
    first.focus();
  }
}

let pressed = null;
addEventListener("click", e => {
  const b = e.target && e.target.closest ? e.target.closest("button") : null;
  pressed = b ? { el: b, t: performance.now() } : null;
}, true);

let cur = null;
let wasOpen = false;
let closer = null;
let clearing = 0;
let frame = 0;

const scrimEl = () => document.getElementById("sheet");
const panelEl = () => document.getElementById("panel");

function place() {
  frame = 0;
  if (!cur) return;
  if (!wideQ.matches) return loose();
  if (!onScreen(cur.btn)) return closer && closer();
  const p = placeAt(cur.panel, cur.btn, { align: "end" });
  cur.panel.style.left = p.x + "px";
  cur.panel.style.top = p.y + "px";
  cur.panel.style.maxHeight = p.h + "px";
}

const soon = e => {
  if (cur && e && e.target && e.target.nodeType === 1 && cur.panel.contains(e.target)) return;
  if (!frame) frame = requestAnimationFrame(place);
};

function keys(e) {
  if (!wasOpen) return;
  if (e.key === "Escape" && !e.defaultPrevented) {
    e.preventDefault();
    if (closer) closer();
    return;
  }
  if (cur) trapTab(e, cur.panel);
}
addEventListener("keydown", keys);

function release() {
  if (!cur) return;
  const { btn, had } = cur;
  if (had == null) btn.removeAttribute("aria-expanded");
  else btn.setAttribute("aria-expanded", had);
  removeEventListener("scroll", soon, true);
  removeEventListener("resize", soon);
  if (frame) cancelAnimationFrame(frame);
  frame = 0;
  cur = null;
  return btn;
}

function loose() {
  release();
  const s = scrimEl();
  const p = panelEl();
  if (s) s.classList.remove("anchored");
  if (p) p.style.left = p.style.top = p.style.maxHeight = "";
}

function attach() {
  clearTimeout(clearing);
  const scrim = scrimEl();
  const panel = panelEl();
  const c = pressed;
  pressed = null;
  const btn = c && performance.now() - c.t < 400 && c.el.isConnected && !scrim.contains(c.el) ? c.el : null;
  if (!btn || !wideQ.matches || !onScreen(btn) || innerHeight - btn.getBoundingClientRect().bottom < ROOM) return loose();
  release();
  cur = { btn, panel, had: btn.getAttribute("aria-expanded") };
  btn.setAttribute("aria-expanded", "true");
  scrim.classList.add("anchored");
  place();
  if (!reduced()) {
    panel.style.transition = "none";
    panel.style.transform = "translateY(-6px)";
    panel.style.opacity = "0";
    void panel.offsetWidth;
    panel.style.transition = panel.style.transform = panel.style.opacity = "";
  }
  addEventListener("scroll", soon, true);
  addEventListener("resize", soon);
  panel.tabIndex = -1;
  if (!panel.contains(document.activeElement)) panel.focus({ preventScroll: true });
}

function detach() {
  const btn = release();
  if (!btn) return;
  const at = document.activeElement;
  const panel = panelEl();
  if ((!at || at === document.body || (panel && panel.contains(at))) && onScreen(btn)) btn.focus({ preventScroll: true });
  clearing = setTimeout(loose, 300);
}

export function followSheet(open, close) {
  closer = close;
  if (open === wasOpen) return;
  wasOpen = open;
  if (open) tick().then(() => wasOpen && attach());
  else detach();
}
