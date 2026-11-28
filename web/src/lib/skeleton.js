import { app } from "./store.svelte.js";

const KEY = "orbit.sk";
const BARS = "h3, .lb, .nm, .sb, .lrow .n, .lrow .v, .figs4 b, .figs4 i, .gsteps > *, .field, .btn";
const MAX = 140;

const seen = el => (el.checkVisibility ? el.checkVisibility({ visibilityProperty: true, opacityProperty: true }) : !!el.offsetParent);
const px = v => Math.round(v * 10) / 10;

function textBox(el) {
  if (el.matches(".field, .btn")) return el.getBoundingClientRect();
  const r = document.createRange();
  r.selectNodeContents(el);
  return r.getBoundingClientRect();
}

export function measure(root, limit) {
  const o = root.getBoundingClientRect();
  const out = [];
  for (const card of root.querySelectorAll(".card, .vital, .dcell")) {
    if (out.length >= MAX || !seen(card)) continue;
    const c = card.getBoundingClientRect();
    if (!c.width || !c.height || c.top - o.top > limit) continue;
    out.push(["c", px(c.left - o.left), px(c.top - o.top), px(c.width), px(c.height)]);
    for (const el of card.querySelectorAll(BARS)) {
      if (out.length >= MAX) break;
      if (!seen(el)) continue;
      const b = textBox(el);
      if (b.width < 4 || b.height < 4 || b.right > c.right + 1 || b.bottom > c.bottom + 1) continue;
      const h = Math.min(b.height, el.matches(".field, .btn") ? b.height : 10);
      out.push([el.matches(".field, .btn") ? "b" : "l", px(b.left - o.left), px(b.top - o.top + (b.height - h) / 2), px(Math.min(b.width, c.width - 16)), px(h)]);
    }
  }
  return out;
}

function load() {
  try {
    return JSON.parse(localStorage.getItem(KEY) || "null") || {};
  } catch (e) {
    return {};
  }
}

function save(rec) {
  try {
    localStorage.setItem(KEY, JSON.stringify(rec));
  } catch (e) {}
}

const mode = () => (matchMedia("(max-width: 700px)").matches ? "m" : "d");

let off = false;

export function record() {
  if (off) return;
  const rec = load();
  const m = mode();
  if (app.me && app.view.name === "list" && app.tab === "overview" && !app.sheet) {
    const col = document.querySelector("#ovv .ovl");
    const top = document.querySelector("#ovv .ovtop");
    if (col && top && col.offsetHeight) {
      const o = top.getBoundingClientRect();
      const ctl = [...top.querySelectorAll("#topr > *")].filter(seen).map(el => {
        const b = el.getBoundingClientRect();
        return ["b", px(o.right - b.right), px(b.top - o.top), px(b.width), px(b.height)];
      });
      const tabs = app.unlocked ? [...document.querySelectorAll(m === "m" ? "#tab button" : "#nav button")].map(b => b.textContent) : [];
      rec[m] = { h: px(col.offsetHeight), col: measure(col, innerHeight * 1.3), top: ctl, tabs, on: 0 };
    }
  }
  const grid = app.view.name === "detail" && document.querySelector("#grid, #mgrid");
  const head = grid && document.querySelector("#dvv .top");
  if (grid && head && grid.offsetHeight) rec["x" + m] = { w: innerWidth, top: head.offsetHeight, h: px(Math.min(grid.offsetHeight, innerHeight * 1.5)), b: measure(grid, innerHeight * 1.3) };
  save(rec);
}

export const shapeOf = kind => {
  const s = load()[kind + mode()];
  return s && (!s.w || Math.abs(s.w - innerWidth) <= 1) ? s : null;
};

let timer = 0;
let later = 0;
export function recordSoon(ms = 900) {
  clearTimeout(timer);
  clearTimeout(later);
  timer = setTimeout(record, ms);
  later = setTimeout(record, ms + 6000);
}

export function forgetShape() {
  off = true;
  clearTimeout(timer);
  clearTimeout(later);
  try {
    localStorage.removeItem(KEY);
  } catch (e) {}
}

addEventListener("pagehide", () => {
  clearTimeout(timer);
  record();
});

export function handOver() {
  const sk = document.getElementById("sk");
  if (!sk) return;
  sk.classList.add("out");
  setTimeout(() => sk.remove(), window.OrbitMotion.prefersReducedMotion() ? 0 : 640);
}
