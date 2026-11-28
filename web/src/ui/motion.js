import { cubicOut } from "svelte/easing";

const reduced = () => window.OrbitMotion.prefersReducedMotion();

export function rise(node, { delay = 0, y = 8, duration = 420 } = {}) {
  if (reduced()) return { duration: 0 };
  return { delay, duration, easing: cubicOut, css: u => `opacity:${u};transform:translateY(${(1 - u) * y}px)` };
}

export function unfold(node, { duration = 220 } = {}) {
  if (reduced()) return { duration: 0 };
  const h = node.offsetHeight;
  return { duration, easing: cubicOut, css: u => `height:${u * h}px;opacity:${u};overflow:hidden` };
}
