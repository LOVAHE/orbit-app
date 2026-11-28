(function () {
  const q = new URLSearchParams(location.search);
  const isShot = q.has("shot");
  let savedMotion = null;
  try { savedMotion = localStorage.getItem("orbit.motion"); } catch (e) {}
  if (q.get("motion") === "reduce" || savedMotion === "reduce") {
    document.documentElement.dataset.motion = "reduce";
  } else if (q.get("motion") === "full") {
    delete document.documentElement.dataset.motion;
  }

  function prefersReducedMotion() {
    if (document.documentElement.dataset.motion === "reduce") return true;
    return !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  }

  function setReducedMotion(on) {
    if (on) {
      document.documentElement.dataset.motion = "reduce";
      try { localStorage.setItem("orbit.motion", "reduce"); } catch (e) {}
    } else {
      delete document.documentElement.dataset.motion;
      try { localStorage.removeItem("orbit.motion"); } catch (e) {}
    }
    document.dispatchEvent(new CustomEvent("orbit:motion", { detail: { reduced: prefersReducedMotion() } }));
  }

  function easeOutCubic(t) { return 1 - Math.pow(1 - t, 3); }
  function easeStandard(t) { return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2; }

  function countUp(el, to, ms = 600, opts = {}) {
    if (!el) return () => {};
    const fmt = opts.format || (v => String(Math.round(v)));
    if (prefersReducedMotion() || isShot || ms <= 0) {
      el.textContent = fmt(to);
      return () => {};
    }
    let raf = 0;
    const t0 = performance.now();
    const from = opts.from != null ? opts.from : 0;
    let lastShown = null;
    function tick(now) {
      const p = Math.min(1, (now - t0) / ms);
      const val = Math.round(from + (to - from) * easeOutCubic(p));
      if (val !== lastShown) {
        lastShown = val;
        el.textContent = fmt(val);
      }
      if (p < 1) raf = requestAnimationFrame(tick);
    }
    el.textContent = fmt(from);
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }

  function tweenNumber(el, to, ms = 300, opts = {}) {
    if (!el) return () => {};
    const decimals = opts.decimals != null ? opts.decimals : 0;
    const suffix = opts.suffix || "";
    const fmt = opts.format || (v => (decimals ? v.toFixed(decimals) : String(Math.round(v))) + suffix);
    const cur = el.dataset.numVal != null ? parseFloat(el.dataset.numVal) : parseFloat(el.textContent);
    const from = Number.isFinite(cur) ? cur : to;
    el.dataset.numVal = String(to);
    if (prefersReducedMotion() || isShot || ms <= 0 || from === to) {
      el.textContent = fmt(to);
      return () => {};
    }
    if (el._tweenRaf) cancelAnimationFrame(el._tweenRaf);
    const t0 = performance.now();
    function tick(now) {
      const p = Math.min(1, (now - t0) / ms);
      const val = from + (to - from) * easeStandard(p);
      el.textContent = fmt(val);
      if (p < 1) el._tweenRaf = requestAnimationFrame(tick);
      else el._tweenRaf = 0;
    }
    el._tweenRaf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(el._tweenRaf);
  }

  function odometer(el, to, ms = 420) {
    if (!el) return;
    const str = String(to);
    if (prefersReducedMotion() || isShot) {
      el.textContent = str;
      el.dataset.odoVal = str;
      return;
    }
    const prev = el.dataset.odoVal;
    el.dataset.odoVal = str;
    const chars = str.split("");
    const needBuild = !el.classList.contains("odo") || el.children.length !== chars.length;
    if (needBuild) {
      el.classList.add("odo");
      el.innerHTML = chars.map(ch => {
        if (!/\d/.test(ch)) return `<span>${ch}</span>`;
        const digits = "0123456789".split("").map(d => `<i>${d}</i>`).join("");
        return `<span class="odo-col"><span class="odo-track" style="transition-duration:${ms}ms">${digits}</span></span>`;
      }).join("");
    }
    const prevChars = (prev != null ? String(prev) : str).padStart(chars.length, "0").split("");
    chars.forEach((ch, idx) => {
      const node = el.children[idx];
      if (!/\d/.test(ch)) {
        node.textContent = ch;
        return;
      }
      const track = node.querySelector(".odo-track");
      const fromD = Number(prevChars[idx]) || 0;
      const toD = Number(ch);
      if (needBuild && prev != null && fromD !== toD) {
        track.style.transition = "none";
        track.style.transform = `translateY(${-fromD}em)`;
        track.getBoundingClientRect();
        track.style.transition = `transform ${ms}ms var(--ease)`;
      }
      requestAnimationFrame(() => {
        track.style.transform = `translateY(${-toD}em)`;
      });
    });
  }

  function stagger(nodes, opts = {}) {
    const list = Array.from(nodes || []).filter(Boolean);
    if (!list.length) return () => {};
    const delay = opts.delay != null ? opts.delay : 120;
    const step = opts.step != null ? opts.step : 40;
    if (prefersReducedMotion() || isShot) {
      list.forEach(n => { n.classList.add("m-stagger", "m-in"); });
      return () => {};
    }
    list.forEach(n => n.classList.add("m-stagger"));
    const timers = [];
    list.forEach((n, i) => {
      const t = setTimeout(() => n.classList.add("m-in"), delay + i * step);
      timers.push(t);
    });
    return () => timers.forEach(clearTimeout);
  }

  function spring(from, to, opts = {}, onFrame) {
    if (typeof opts === "function") { onFrame = opts; opts = {}; }
    if (prefersReducedMotion() || isShot) {
      if (onFrame) onFrame(to);
      if (opts.onComplete) opts.onComplete();
      return () => {};
    }
    const stiffness = opts.stiffness != null ? opts.stiffness : 320;
    const damping = opts.damping != null ? opts.damping : 26;
    const mass = opts.mass != null ? opts.mass : 1;
    let x = from;
    let v = opts.velocity != null ? opts.velocity : 0;
    let raf = 0;
    let last = performance.now();
    function tick(now) {
      const dt = Math.min(0.032, (now - last) / 1000);
      last = now;
      const f = -stiffness * (x - to) - damping * v;
      v += (f / mass) * dt;
      x += v * dt;
      if (onFrame) onFrame(x);
      if (Math.abs(x - to) < 0.35 && Math.abs(v) < 0.35) {
        if (onFrame) onFrame(to);
        if (opts.onComplete) opts.onComplete();
        return;
      }
      raf = requestAnimationFrame(tick);
    }
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }

  function sheet(el, detents = [0.38, 0.92], opts = {}) {
    if (!el) return null;
    const sorted = detents.slice().sort((a, b) => a - b);
    const backdrop = opts.backdrop || null;
    const bottomInset = opts.bottomInset != null ? opts.bottomInset : 0;
    let vh = window.innerHeight;
    let currentIdx = opts.initial != null ? opts.initial : 0;
    let currentY = 0;
    let cancelSpring = null;
    let dragging = false;
    let startY = 0;
    let startPos = 0;
    let samples = [];

    function detentY(frac) {
      const h = Math.round(vh * frac);
      return Math.max(0, vh - h);
    }

    function applyPos(y) {
      const minY = detentY(sorted[sorted.length - 1]);
      const maxY = detentY(sorted[0]);
      const clamped = Math.max(minY - 24, Math.min(maxY + 48, y));
      currentY = clamped;
      el.style.height = Math.round(vh * sorted[sorted.length - 1]) + "px";
      const offset = clamped - minY;
      el.style.transform = `translate3d(0, ${offset.toFixed(1)}px, 0)`;
      if (backdrop && !prefersReducedMotion()) {
        const span = Math.max(1, maxY - minY);
        const progress = Math.max(0, Math.min(1, 1 - (clamped - minY) / span));
        const sc = 1 - progress * 0.02;
        backdrop.style.transform = `scale(${sc.toFixed(4)})`;
      }
      if (opts.onMove) opts.onMove(clamped, currentIdx);
    }

    function snapTo(idx, velocity = 0) {
      currentIdx = Math.max(0, Math.min(sorted.length - 1, idx));
      const target = detentY(sorted[currentIdx]);
      if (cancelSpring) cancelSpring();
      cancelSpring = spring(currentY, target, {
        stiffness: 300,
        damping: 25,
        velocity: velocity * 1000,
        onComplete: () => { if (opts.onSnap) opts.onSnap(currentIdx); },
      }, applyPos);
    }

    const handle = el.querySelector(".grab-zone") || el;
    function onDown(e) {
      if (e.target.closest("a, button, input") && !e.target.closest(".grab-zone")) return;
      const scroll = el.querySelector(".sheet-scroll");
      if (scroll && scroll.contains(e.target) && scroll.scrollTop > 0 && currentIdx === sorted.length - 1) return;
      if (cancelSpring) cancelSpring();
      dragging = true;
      startY = e.clientY;
      startPos = currentY;
      samples = [{ y: e.clientY, t: performance.now() }];
      if (handle.setPointerCapture) { try { handle.setPointerCapture(e.pointerId); } catch (err) {} }
    }

    function onMove(e) {
      if (!dragging) return;
      const dy = e.clientY - startY;
      applyPos(startPos + dy);
      const now = performance.now();
      samples.push({ y: e.clientY, t: now });
      while (samples.length > 2 && now - samples[0].t > 120) samples.shift();
    }

    function onUp() {
      if (!dragging) return;
      dragging = false;
      let vel = 0;
      if (samples.length >= 2) {
        const first = samples[0], last = samples[samples.length - 1];
        const dt = last.t - first.t;
        if (dt > 0) vel = (last.y - first.y) / dt;
      }
      let nextIdx = currentIdx;
      if (vel < -0.5) nextIdx = Math.min(sorted.length - 1, currentIdx + 1);
      else if (vel > 0.5) nextIdx = Math.max(0, currentIdx - 1);
      else {
        let best = 0, bestD = Infinity;
        sorted.forEach((f, i) => {
          const d = Math.abs(currentY - detentY(f));
          if (d < bestD) { bestD = d; best = i; }
        });
        nextIdx = best;
      }
      snapTo(nextIdx, vel);
    }

    function onResize() {
      vh = window.innerHeight;
      applyPos(detentY(sorted[currentIdx]));
    }

    el.style.paddingBottom = bottomInset + "px";
    applyPos(detentY(sorted[currentIdx]));
    handle.addEventListener("pointerdown", onDown);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onUp);
    window.addEventListener("resize", onResize);

    return {
      snapTo,
      getIndex: () => currentIdx,
      destroy() {
        if (cancelSpring) cancelSpring();
        handle.removeEventListener("pointerdown", onDown);
        window.removeEventListener("pointermove", onMove);
        window.removeEventListener("pointerup", onUp);
        window.removeEventListener("pointercancel", onUp);
        window.removeEventListener("resize", onResize);
      },
    };
  }

  function initSeg(segEl, onChange) {
    if (!segEl) return null;
    let ind = segEl.querySelector(".seg-ind");
    if (!ind) {
      ind = document.createElement("span");
      ind.className = "seg-ind";
      segEl.prepend(ind);
    }
    segEl.classList.add("has-ind");

    function place(active, immediate) {
      const a = active || segEl.querySelector("a.on") || segEl.querySelector("a");
      if (!a) return;
      if (immediate) ind.style.transition = "none";
      ind.style.width = a.offsetWidth + "px";
      ind.style.transform = `translateX(${a.offsetLeft}px)`;
      if (immediate) {
        ind.getBoundingClientRect();
        ind.style.transition = "";
      }
    }

    place(null, true);
    requestAnimationFrame(() => place(null, true));
    window.addEventListener("resize", () => place(null, true));

    segEl.addEventListener("click", e => {
      const a = e.target.closest("a");
      if (!a || !segEl.contains(a)) return;
      segEl.querySelectorAll("a").forEach(x => x.classList.toggle("on", x === a));
      place(a, false);
      if (onChange) onChange(a, Array.from(segEl.querySelectorAll("a")).indexOf(a));
    });

    return {
      select(elOrIdx, immediate = false) {
        const items = Array.from(segEl.querySelectorAll("a"));
        const a = typeof elOrIdx === "number" ? items[elOrIdx] : elOrIdx;
        if (!a) return;
        items.forEach(x => x.classList.toggle("on", x === a));
        place(a, immediate);
      },
      refresh: () => place(null, true),
    };
  }

  function initTabbar(navEl, onChange) {
    if (!navEl) return;
    navEl.addEventListener("click", e => {
      const a = e.target.closest("a");
      if (!a || !navEl.contains(a)) return;
      navEl.querySelectorAll("a").forEach(x => {
        x.classList.toggle("on", x === a);
        x.classList.remove("pop");
      });
      if (!prefersReducedMotion()) {
        void a.offsetWidth;
        a.classList.add("pop");
      }
      if (onChange) onChange(a, Array.from(navEl.querySelectorAll("a")).indexOf(a));
    });
  }

  function sparkSlide(svgEl, initialVals, w, h, opts = {}) {
    if (!svgEl) return null;
    const stroke = opts.stroke || "var(--accent)";
    const fill = opts.fill || "var(--accent-soft)";
    const max = opts.max || 100;
    const vals = initialVals.slice();
    const n = vals.length;
    const step = w / Math.max(1, n - 1);
    svgEl.setAttribute("viewBox", `0 0 ${w} ${h}`);
    svgEl.setAttribute("preserveAspectRatio", "none");
    svgEl.classList.add("spark-svg");
    svgEl.innerHTML = `<g class="spark-track"><path class="spark-area" fill="${fill}"/><path class="spark-line" fill="none" stroke="${stroke}" stroke-width="${opts.strokeWidth || 1.6}" stroke-linecap="round" stroke-linejoin="round"/></g>`;
    const track = svgEl.querySelector(".spark-track");
    const area = svgEl.querySelector(".spark-area");
    const line = svgEl.querySelector(".spark-line");

    function build(arr) {
      const pts = arr.map((v, i) => `${(i * step).toFixed(1)},${(h - (Math.max(0, Math.min(max, v)) / max) * (h - 4) - 2).toFixed(1)}`);
      const d = "M" + pts.join("L");
      line.setAttribute("d", d);
      if (opts.area !== false) {
        const lastX = ((arr.length - 1) * step).toFixed(1);
        area.setAttribute("d", `${d}L${lastX},${h}L0,${h}Z`);
      } else {
        area.setAttribute("d", "");
      }
    }

    build(vals);

    return {
      push(nextVal) {
        if (prefersReducedMotion() || isShot) {
          vals.shift();
          vals.push(nextVal);
          build(vals);
          return;
        }
        const extended = vals.concat([nextVal]);
        track.classList.remove("slide");
        track.style.transform = "translateX(0px)";
        build(extended);
        track.getBoundingClientRect();
        track.classList.add("slide");
        track.style.transform = `translateX(${(-step).toFixed(2)}px)`;
        setTimeout(() => {
          vals.shift();
          vals.push(nextVal);
          track.classList.remove("slide");
          track.style.transform = "translateX(0px)";
          build(vals);
        }, 310);
      },
      setData(nextArr) {
        vals.length = 0;
        nextArr.forEach(v => vals.push(v));
        track.classList.remove("slide");
        track.style.transform = "translateX(0px)";
        build(vals);
      },
    };
  }

  function connectProgress(container, labels) {
    if (!container) return null;
    const list = labels || ["Connecting", "Verifying host key", "Signing in with key", "Reading system"];
    container.innerHTML = `<div class="conn-wrap"><div class="conn-line"><div class="conn-fill"></div></div><div class="conn-steps">${list.map((l, i) => `<span class="conn-step" data-i="${i}"><span class="mark"></span>${l}</span>`).join("")}<span class="conn-reason"></span></div></div>`;
    const wrap = container.querySelector(".conn-wrap");
    const fill = container.querySelector(".conn-fill");
    const stepEls = Array.from(container.querySelectorAll(".conn-step"));
    const reasonEl = container.querySelector(".conn-reason");

    return {
      step(idx) {
        wrap.classList.remove("err");
        reasonEl.textContent = "";
        stepEls.forEach((el, i) => {
          el.classList.toggle("done", i < idx);
          el.classList.toggle("active", i === idx);
          el.classList.remove("err");
          el.querySelector(".mark").textContent = i < idx ? "✓" : "";
        });
        const frac = Math.min(1, (idx + 0.35) / list.length);
        fill.style.transform = `scaleX(${frac.toFixed(3)})`;
      },
      done() {
        wrap.classList.remove("err");
        reasonEl.textContent = "";
        stepEls.forEach(el => {
          el.classList.remove("active", "err");
          el.classList.add("done");
          el.querySelector(".mark").textContent = "✓";
        });
        fill.style.transform = "scaleX(1)";
      },
      fail(idx, reason) {
        wrap.classList.add("err");
        stepEls.forEach((el, i) => {
          el.classList.toggle("done", i < idx);
          el.classList.remove("active");
          el.classList.toggle("err", i === idx);
          el.querySelector(".mark").textContent = i < idx ? "✓" : i === idx ? "×" : "";
        });
        const frac = Math.min(1, (idx + 0.5) / list.length);
        fill.style.transform = `scaleX(${frac.toFixed(3)})`;
        reasonEl.textContent = reason || "Connection failed";
      },
    };
  }

  function navigateWithTransition(url, opts = {}) {
    const dir = opts.direction || "forward";
    try { sessionStorage.setItem("orbit.navDir", dir); } catch (e) {}
    if (opts.sharedTitleEl) opts.sharedTitleEl.classList.add("vt-title");
    if (opts.sharedDotEl) opts.sharedDotEl.classList.add("vt-dot");
    if (dir === "back") document.documentElement.dataset.nav = "back";
    else delete document.documentElement.dataset.nav;
    if (prefersReducedMotion()) {
      location.href = url;
      return;
    }
    if (typeof document.startViewTransition === "function") {
      location.href = url;
      return;
    }
    document.body.classList.add("m-page-leave");
    setTimeout(() => { location.href = url; }, 140);
  }

  let themeTimer = 0;
  document.addEventListener("orbit:accent", () => {
    if (prefersReducedMotion()) return;
    document.documentElement.classList.add("m-theme-transition");
    clearTimeout(themeTimer);
    themeTimer = setTimeout(() => document.documentElement.classList.remove("m-theme-transition"), 260);
  });

  try {
    const navDir = sessionStorage.getItem("orbit.navDir");
    if (navDir) {
      sessionStorage.removeItem("orbit.navDir");
      if (navDir === "back") document.documentElement.dataset.nav = "back";
      if (!prefersReducedMotion() && !isShot && typeof document.startViewTransition !== "function") {
        document.addEventListener("DOMContentLoaded", () => {
          document.body.classList.add(navDir === "back" ? "m-page-enter-back" : "m-page-enter");
        });
      }
    }
  } catch (e) {}

  window.OrbitMotion = {
    prefersReducedMotion,
    setReducedMotion,
    countUp,
    tweenNumber,
    odometer,
    stagger,
    spring,
    sheet,
    initSeg,
    initTabbar,
    sparkSlide,
    connectProgress,
    navigateWithTransition,
    isShot,
  };
})();
