(function () {
  const TICKS = 4, GAP = 8;
  window.OrbitWheel = function (el, items, index, onChange, fine, buzz) {
    const STEP = fine ? GAP : TICKS * GAP;
    const FLING = fine ? 40 : 2;
    const last = items.length - 1;
    const clamp = i => Math.max(0, Math.min(last, i));
    el.classList.add("wheel");
    el.innerHTML = `<b class="wv"></b><span class="wrw"><span class="wr" tabindex="0" role="slider" aria-valuemin="0" aria-valuemax="${last}"><span class="wt">${fine ? items.map((it, i) => `<i class="${it.major ? "mj" : "sn"}"></i>`).join("") : items.map((_, i) => `<i class="mj"></i>${i < last ? "<i></i>".repeat(TICKS - 1) : ""}`).join("")}</span></span><i class="wm"></i></span>`;
    const label = el.querySelector(".wv"), track = el.querySelector(".wr");
    let cur = clamp(index), shown = -1, settle = 0, acc = 0, drag = null, moved = false, byUser = false;
    const show = i => {
      if (i === shown) return;
      if (shown !== -1) { if (buzz) buzz(); else if (navigator.vibrate) { try { navigator.vibrate(4); } catch (e) {} } }
      shown = i;
      label.textContent = items[i].label;
      track.setAttribute("aria-valuenow", i);
      track.setAttribute("aria-valuetext", items[i].label);
    };
    let aim = null;
    const commit = () => {
      aim = null;
      if (!track.isConnected) return;
      if (!byUser) { show(cur); if (Math.abs(track.scrollLeft - cur * STEP) > 1) track.scrollLeft = cur * STEP; return; }
      byUser = false;
      const i = clamp(Math.round(track.scrollLeft / STEP));
      show(i);
      if (i !== cur) { cur = i; onChange && onChange(items[cur], cur); }
    };
    track.addEventListener("touchstart", () => { byUser = true; }, { passive: true });
    const go = (i, smooth) => track.scrollTo({ left: clamp(i) * STEP, behavior: smooth ? "smooth" : "auto" });
    track.addEventListener("scroll", () => {
      show(clamp(Math.round(track.scrollLeft / STEP)));
      clearTimeout(settle);
      if (!drag) settle = setTimeout(commit, 140);
    });
    track.addEventListener("wheel", e => {
      e.preventDefault();
      byUser = true;
      acc += Math.abs(e.deltaX) > Math.abs(e.deltaY) ? e.deltaX : e.deltaY;
      if (Math.abs(acc) < 30) return;
      go(shown + Math.sign(acc), true);
      acc = 0;
    }, { passive: false });
    track.addEventListener("pointerdown", e => {
      byUser = true;
      aim = null;
      if (e.pointerType !== "mouse" || e.button !== 0) return;
      drag = { x: e.clientX, left: track.scrollLeft, t: performance.now(), v: 0, px: e.clientX };
      moved = false;
      track.classList.add("drag");
      track.setPointerCapture(e.pointerId);
    });
    track.addEventListener("pointermove", e => {
      if (!drag) return;
      const now = performance.now(), dt = Math.max(1, now - drag.t);
      drag.v = drag.v * 0.6 + ((drag.px - e.clientX) / dt) * 0.4;
      drag.px = e.clientX; drag.t = now;
      if (Math.abs(e.clientX - drag.x) > 3) moved = true;
      track.scrollLeft = drag.left + drag.x - e.clientX;
    });
    const release = e => {
      if (!drag) return;
      const target = track.scrollLeft + Math.max(-STEP * FLING, Math.min(STEP * FLING, drag.v * 140 * (fine ? 4 : 1)));
      drag = null;
      track.classList.remove("drag");
      if (moved) go(Math.round(target / STEP), true);
      else { const r = track.getBoundingClientRect(); go(Math.round((track.scrollLeft + e.clientX - r.left - r.width / 2) / STEP), true); }
    };
    track.addEventListener("pointerup", release);
    track.addEventListener("pointercancel", release);
    track.addEventListener("keydown", e => {
      const d = e.key === "ArrowRight" || e.key === "ArrowUp" ? 1 : e.key === "ArrowLeft" || e.key === "ArrowDown" ? -1 : 0;
      if (!d) return;
      e.preventDefault();
      byUser = true;
      aim = clamp((aim === null ? shown : aim) + d);
      go(aim, true);
    });
    show(cur);
    track.scrollLeft = cur * STEP;
    return { get value() { return items[cur]; }, get index() { return cur; }, set: i => { cur = clamp(i); show(cur); go(cur, false); } };
  };
})();
