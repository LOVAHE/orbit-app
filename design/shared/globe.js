(function () {
  let maskCache = null;
  function landMask() {
    if (maskCache) return maskCache;
    const W = 1440, H = 720;
    const c = document.createElement("canvas");
    c.width = W; c.height = H;
    const ctx = c.getContext("2d");
    const land = topojson.feature(LAND, LAND.objects.land);
    const proj = d3.geoEquirectangular().fitSize([W, H], { type: "Sphere" });
    ctx.fillStyle = "#000";
    ctx.beginPath();
    d3.geoPath(proj, ctx)(land);
    ctx.fill();
    const data = ctx.getImageData(0, 0, W, H).data;
    maskCache = { land, test(lon, lat) {
      const [x, y] = proj([lon, lat]);
      const i = (Math.min(H - 1, Math.max(0, y | 0)) * W + Math.min(W - 1, Math.max(0, x | 0))) * 4 + 3;
      return data[i] > 128;
    } };
    return maskCache;
  }

  function dots(count) {
    const m = landMask();
    const pts = [];
    const g = Math.PI * (3 - Math.sqrt(5));
    for (let i = 0; i < count; i++) {
      const y = 1 - (i / (count - 1)) * 2;
      const r = Math.sqrt(1 - y * y);
      const t = g * i;
      const lon = (Math.atan2(Math.sin(t) * r, Math.cos(t) * r) * 180) / Math.PI;
      const lat = (Math.asin(y) * 180) / Math.PI;
      if (m.test(lon, lat)) pts.push([lon, lat]);
    }
    return pts;
  }

  function resolveColor(col) {
    if (!col || typeof col !== "string") return col;
    if (!resolveColor._ctx) {
      const cv = document.createElement("canvas");
      cv.width = 1; cv.height = 1;
      resolveColor._ctx = cv.getContext("2d", { willReadFrequently: true });
    }
    const ctx = resolveColor._ctx;
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = col;
    ctx.fillRect(0, 0, 1, 1);
    const d = ctx.getImageData(0, 0, 1, 1).data;
    return `rgba(${d[0]},${d[1]},${d[2]},${(d[3] / 255).toFixed(3)})`;
  }

  function isReduced() {
    if (window.OrbitMotion && window.OrbitMotion.prefersReducedMotion) return window.OrbitMotion.prefersReducedMotion();
    return document.documentElement.dataset.motion === "reduce" || !!(window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches);
  }

  function easeStandard(t) {
    return t < 0.5 ? 4 * t * t * t : 1 - Math.pow(-2 * t + 2, 3) / 2;
  }

  const STATUS = { ok: "ok", warn: "warn", down: "down" };

  window.createGlobe = function (canvas, opt) {
    const isShot = /shot/.test(location.search);
    const o = Object.assign({
      style: "dots", rotate: [-125, -18], scale: 0.46, dotCount: 42000, dotSize: 1.1,
      colors: {}, markers: [], arcs: true, selected: null, labels: false, graticule: false,
      autoRotate: !isShot, autoRotateSpeed: 2, tilt: 0, enterDelta: 0, enterDuration: 600,
      homeMarker: null, interactive: true,
    }, opt);
    const c = Object.assign({
      sphere: "#0b0d14", sphereEdge: "rgba(120,150,255,.25)", land: "#8fa3c8", dot: "rgba(190,205,255,1)",
      grid: "rgba(255,255,255,.06)", arc: "rgba(120,170,255,.55)", ok: "#34d399", warn: "#fbbf24", down: "#f87171",
      halo: true, label: "rgba(255,255,255,.8)", atmosphere: null, shade: null,
    }, o.colors);

    const ctx = canvas.getContext("2d");
    const proj = d3.geoOrthographic().clipAngle(90).precision(0.3);
    const path = d3.geoPath(proj, ctx);
    const m = landMask();
    const pts = o.style === "dots" ? dots(o.dotCount) : null;
    const RAD = Math.PI / 180;
    const SHADES = 12;
    const unit = pts ? new Float64Array(pts.length * 3) : null;
    if (pts) for (let i = 0; i < pts.length; i++) {
      const lon = pts[i][0] * RAD, lat = pts[i][1] * RAD, cosLat = Math.cos(lat);
      unit[i * 3] = Math.cos(lon) * cosLat; unit[i * 3 + 1] = Math.sin(lon) * cosLat; unit[i * 3 + 2] = Math.sin(lat);
    }
    const grat = d3.geoGraticule10();
    let rot = o.rotate.slice();
    let W = 0, H = 0, R = 0, dpr = 1;

    let paused = false;
    let hovered = false;
    let dragging = false;
    let shade = null;
    let spot = null;
    let hidden = document.hidden;
    let offscreen = false;
    let vel = [0, 0];
    let focusAnim = null;
    let enterAnim = null;
    let colorAnim = null;
    const pulses = [];
    const selectHandlers = [];
    const moveHandlers = [];
    let rafId = 0;
    let lastT = 0;

    if (o.enterDelta && !isShot && !isReduced()) {
      const targetLon = o.rotate[0];
      rot[0] = targetLon - o.enterDelta;
      enterAnim = { from: rot[0], to: targetLon, start: 0, dur: o.enterDuration };
    }

    function size() {
      dpr = window.devicePixelRatio || 1;
      const b = canvas.getBoundingClientRect();
      W = b.width; H = b.height;
      canvas.width = Math.max(1, Math.round(W * dpr));
      canvas.height = Math.max(1, Math.round(H * dpr));
      R = Math.min(W, H) * o.scale;
      proj.translate([W / 2 + (o.offset ? o.offset[0] * W : 0), H / 2 + (o.offset ? o.offset[1] * H : 0)]).scale(R);
    }

    function shouldAutoRotate() {
      return o.autoRotate && !isReduced() && !paused && !hovered && !dragging && !o.selected && !hidden && !offscreen && !focusAnim && !enterAnim;
    }

    function needsFrame() {
      if (hidden || offscreen) return false;
      if (shouldAutoRotate()) return true;
      if (focusAnim || enterAnim || colorAnim) return true;
      if (pulses.length > 0) return true;
      if (!isReduced() && (Math.abs(vel[0]) > 0.002 || Math.abs(vel[1]) > 0.002)) return true;
      if (c.halo && !isReduced() && o.markers.some(s => s.status !== "ok")) return true;
      return false;
    }

    function wake() {
      if (rafId) return;
      lastT = 0;
      rafId = requestAnimationFrame(loop);
    }

    function emitMove() {
      for (const fn of moveHandlers) fn();
    }

    function draw(t) {
      if (!W || !H) return;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      ctx.clearRect(0, 0, W, H);
      proj.rotate([rot[0], rot[1], o.tilt]);
      const [cx, cy] = proj.translate();

      if (c.atmosphere) {
        const g = ctx.createRadialGradient(cx, cy, R * 0.9, cx, cy, R * 1.35);
        g.addColorStop(0, c.atmosphere);
        g.addColorStop(1, "rgba(0,0,0,0)");
        ctx.fillStyle = g;
        ctx.fillRect(0, 0, W, H);
      }
      ctx.beginPath(); path({ type: "Sphere" });
      if (Array.isArray(c.sphere)) {
        const g = ctx.createRadialGradient(cx - R * 0.35, cy - R * 0.4, R * 0.1, cx, cy, R);
        c.sphere.forEach((s, i) => g.addColorStop(i / Math.max(1, c.sphere.length - 1), s));
        ctx.fillStyle = g;
      } else ctx.fillStyle = c.sphere;
      ctx.fill();

      if (o.graticule || o.style === "wire") {
        ctx.beginPath(); path(grat); ctx.strokeStyle = c.grid; ctx.lineWidth = 0.6; ctx.stroke();
      }

      const center = [-rot[0], -rot[1]];
      if (o.style === "dots") {
        ctx.fillStyle = c.dot;
        const dotScale = o.dotSize;
        const sl = Math.sin(rot[0] * RAD), cl = Math.cos(rot[0] * RAD), sp = Math.sin(rot[1] * RAD), cp = Math.cos(rot[1] * RAD), sg = Math.sin(o.tilt * RAD), cg = Math.cos(o.tilt * RAD);
        const scale = proj.scale();
        if (!shade || shade.length < pts.length) {
          shade = new Uint8Array(pts.length);
          spot = new Float32Array(pts.length * 3);
        }
        let seen = 0;
        for (let i = 0; i < pts.length; i++) {
          const j = i * 3, ux = unit[j], uy = unit[j + 1], uz = unit[j + 2];
          const ax = ux * cl - uy * sl, ay = ux * sl + uy * cl;
          const f = ax * cp - uz * sp;
          if (f <= 0) continue;
          const k = uz * cp + ax * sp;
          const n = seen * 3;
          spot[n] = cx + scale * (ay * cg - k * sg);
          spot[n + 1] = cy - scale * (k * cg + ay * sg);
          spot[n + 2] = dotScale * (0.55 + 0.45 * f);
          shade[seen++] = Math.min(SHADES - 1, (f * SHADES) | 0);
        }
        for (let b = 0; b < SHADES; b++) {
          ctx.globalAlpha = 0.15 + 0.85 * ((b + 0.5) / SHADES);
          ctx.beginPath();
          for (let i = 0; i < seen; i++) {
            if (shade[i] !== b) continue;
            const n = i * 3, s = spot[n + 2];
            ctx.rect(spot[n] - s / 2, spot[n + 1] - s / 2, s, s);
          }
          ctx.fill();
        }
        ctx.globalAlpha = 1;
      } else if (o.style === "solid") {
        ctx.beginPath(); path(m.land); ctx.fillStyle = c.land; ctx.fill();
        if (c.coast) { ctx.strokeStyle = c.coast; ctx.lineWidth = 0.6; ctx.stroke(); }
      } else if (o.style === "wire") {
        ctx.beginPath(); path(m.land); ctx.fillStyle = c.land; ctx.fill();
        ctx.strokeStyle = c.coast || c.dot; ctx.lineWidth = 0.7; ctx.stroke();
      }

      if (c.shade) {
        const g = ctx.createRadialGradient(cx - R * 0.3, cy - R * 0.35, R * 0.2, cx, cy, R * 1.02);
        g.addColorStop(0, "rgba(0,0,0,0)");
        g.addColorStop(1, c.shade);
        ctx.beginPath(); path({ type: "Sphere" }); ctx.fillStyle = g; ctx.fill();
      }
      ctx.beginPath(); path({ type: "Sphere" }); ctx.strokeStyle = c.sphereEdge; ctx.lineWidth = 1; ctx.stroke();

      if (o.arcs && window.FLEET && FLEET.home) {
        const home = [FLEET.home.lon, FLEET.home.lat];
        for (const s of o.markers) {
          if (s.city === "Tokyo") continue;
          ctx.beginPath();
          path({ type: "LineString", coordinates: [home, [s.lon, s.lat]] });
          ctx.strokeStyle = s.status === "down" ? c.down : s.status === "warn" ? c.warn : c.arc;
          ctx.globalAlpha = s.status === "ok" ? 0.6 : 0.9;
          ctx.lineWidth = s.status === "ok" ? 0.9 : 1.3;
          ctx.setLineDash(s.status === "down" ? [3, 4] : []);
          ctx.stroke();
          ctx.setLineDash([]);
          ctx.globalAlpha = 1;
        }
      }

      if (o.homeMarker) {
        const hp = [o.homeMarker.lon, o.homeMarker.lat];
        if (d3.geoDistance(hp, center) < Math.PI / 2 - 0.02) {
          const [hx, hy] = proj(hp);
          ctx.beginPath(); ctx.arc(hx, hy, 3.6, 0, Math.PI * 2);
          ctx.fillStyle = c.selected || c.ok; ctx.fill();
          if (c.markerRing) { ctx.lineWidth = 1.5; ctx.strokeStyle = c.markerRing; ctx.stroke(); }
        }
      }

      const pulsePhase = t ? (t / 1600) % 1 : 0.35;
      const placed = [];
      const ordered = [...o.markers].sort((m1, m2) => (m2.status !== "ok" || m2.id === o.selected) - (m1.status !== "ok" || m1.id === o.selected));
      for (const s of ordered) {
        const p = [s.lon, s.lat];
        if (d3.geoDistance(p, center) > Math.PI / 2 - 0.02) continue;
        const [x, y] = proj(p);
        const col = c[STATUS[s.status]] || c.ok;
        const sel = o.selected === s.id;
        if (c.halo && s.status !== "ok") {
          ctx.beginPath(); ctx.arc(x, y, 4 + pulsePhase * 16, 0, Math.PI * 2);
          ctx.strokeStyle = col; ctx.globalAlpha = (1 - pulsePhase) * 0.8; ctx.lineWidth = 1.2; ctx.stroke();
          ctx.globalAlpha = 1;
        }
        if (c.halo) {
          const g = ctx.createRadialGradient(x, y, 0, x, y, 12);
          g.addColorStop(0, col + "66"); g.addColorStop(1, col + "00");
          ctx.fillStyle = g; ctx.beginPath(); ctx.arc(x, y, 12, 0, Math.PI * 2); ctx.fill();
        }
        if (o.markerShape === "square") {
          ctx.fillStyle = col; ctx.fillRect(x - 3, y - 3, 6, 6);
          if (sel) { ctx.strokeStyle = col; ctx.lineWidth = 1; ctx.strokeRect(x - 7.5, y - 7.5, 15, 15); }
        } else {
          ctx.beginPath(); ctx.arc(x, y, sel ? 4.5 : 3.2, 0, Math.PI * 2);
          ctx.fillStyle = col; ctx.fill();
          if (c.markerRing) { ctx.lineWidth = 1.5; ctx.strokeStyle = c.markerRing; ctx.stroke(); }
          if (sel) { ctx.beginPath(); ctx.arc(x, y, 9, 0, Math.PI * 2); ctx.strokeStyle = c.selected || col; ctx.lineWidth = 1.5; ctx.stroke(); }
        }
        if (o.labels && (s.status !== "ok" || sel || o.labels === "all")) {
          ctx.font = o.labelFont || "500 11px Inter, sans-serif";
          const txt = o.labelText ? o.labelText(s) : s.city;
          if (txt) {
            const w = ctx.measureText(txt).width, box = [x + 9, y - 7, x + 9 + w, y + 6];
            if (!placed.some(q => box[0] < q[2] && box[2] > q[0] && box[1] < q[3] && box[3] > q[1])) {
              placed.push(box);
              if (c.labelBg) { ctx.fillStyle = c.labelBg; ctx.fillRect(box[0] - 4, box[1] - 2, w + 8, 16); }
              ctx.fillStyle = c.label;
              ctx.fillText(txt, x + 9, y + 4);
            }
          }
        }
      }

      if (pulses.length && !isReduced()) {
        for (let i = pulses.length - 1; i >= 0; i--) {
          const pl = pulses[i];
          if (!pl.start) pl.start = t;
          const prog = (t - pl.start) / pl.dur;
          if (prog >= 1) { pulses.splice(i, 1); continue; }
          const s = o.markers.find(x => x.id === pl.id);
          if (!s) { pulses.splice(i, 1); continue; }
          const p = [s.lon, s.lat];
          if (d3.geoDistance(p, center) > Math.PI / 2 - 0.02) continue;
          const [x, y] = proj(p);
          const eased = 1 - Math.pow(1 - prog, 2.5);
          const rad = 4 + eased * 14;
          const col = c[STATUS[pl.status || s.status]] || c.warn;
          ctx.beginPath();
          ctx.arc(x, y, rad, 0, Math.PI * 2);
          ctx.strokeStyle = col;
          ctx.globalAlpha = 0.8 * (1 - prog);
          ctx.lineWidth = 1.6;
          ctx.stroke();
          ctx.globalAlpha = 1;
        }
      }
    }

    function loop(t) {
      rafId = 0;
      const dt = lastT ? Math.min(50, t - lastT) : 16.667;
      lastT = t;
      let moved = false;

      if (enterAnim) {
        if (!enterAnim.start) enterAnim.start = t;
        const p = Math.min(1, (t - enterAnim.start) / enterAnim.dur);
        rot[0] = enterAnim.from + (enterAnim.to - enterAnim.from) * easeStandard(p);
        moved = true;
        if (p >= 1) enterAnim = null;
      }

      if (focusAnim) {
        if (!focusAnim.start) focusAnim.start = t;
        const p = Math.min(1, (t - focusAnim.start) / focusAnim.dur);
        const e = easeStandard(p);
        const cur = focusAnim.interp(e);
        rot[0] = -cur[0];
        rot[1] = Math.max(-60, Math.min(60, -cur[1]));
        moved = true;
        if (p >= 1) {
          const cb = focusAnim.cb;
          focusAnim = null;
          draw(t);
          emitMove();
          if (cb) cb();
          if (needsFrame()) wake();
          return;
        }
      } else if (!dragging && !enterAnim) {
        if (!isReduced() && (Math.abs(vel[0]) > 0.002 || Math.abs(vel[1]) > 0.002)) {
          const decay = Math.pow(0.92, dt / 16.667);
          rot[0] += vel[0] * (dt / 16.667);
          rot[1] = Math.max(-60, Math.min(60, rot[1] + vel[1] * (dt / 16.667)));
          vel[0] *= decay;
          vel[1] *= decay;
          if (Math.abs(vel[0]) <= 0.002) vel[0] = 0;
          if (Math.abs(vel[1]) <= 0.002) vel[1] = 0;
          moved = true;
        } else if (shouldAutoRotate()) {
          rot[0] += (o.autoRotateSpeed / 1000) * dt;
          moved = true;
        }
      }

      if (colorAnim) {
        if (!colorAnim.start) colorAnim.start = t;
        const p = Math.min(1, (t - colorAnim.start) / colorAnim.dur);
        const e = easeStandard(p);
        for (const k of Object.keys(colorAnim.interps)) {
          const fn = colorAnim.interps[k];
          c[k] = Array.isArray(fn) ? fn.map(f => f(e)) : fn(e);
        }
        if (p >= 1) {
          Object.assign(c, colorAnim.target);
          colorAnim = null;
        }
      }

      draw(t);
      if (moved) emitMove();
      if (needsFrame()) rafId = requestAnimationFrame(loop);
    }

    function hitTest(clientX, clientY, radius = 10) {
      const b = canvas.getBoundingClientRect();
      const mx = clientX - b.left, my = clientY - b.top;
      proj.rotate([rot[0], rot[1], o.tilt]);
      const center = [-rot[0], -rot[1]];
      let best = null, bestD = radius;
      for (const s of o.markers) {
        const p = [s.lon, s.lat];
        if (d3.geoDistance(p, center) > Math.PI / 2 - 0.02) continue;
        const [x, y] = proj(p);
        const d = Math.hypot(x - mx, y - my);
        if (d <= bestD) { bestD = d; best = s; }
      }
      return best;
    }

    size();
    draw(0);
    if (needsFrame()) wake();

    window.addEventListener("resize", () => { size(); draw(0); emitMove(); });
    document.addEventListener("visibilitychange", () => {
      hidden = document.hidden;
      if (!hidden && needsFrame()) wake();
    });
    document.addEventListener("orbit:motion", () => {
      if (isReduced()) {
        vel = [0, 0];
        if (enterAnim) { rot[0] = enterAnim.to; enterAnim = null; }
        draw(0);
        emitMove();
      } else if (needsFrame()) {
        wake();
      }
    });

    if (typeof IntersectionObserver === "function") {
      const io = new IntersectionObserver(entries => {
        offscreen = !entries[0].isIntersecting;
        if (!offscreen && needsFrame()) wake();
      }, { threshold: 0.05 });
      io.observe(canvas);
    }

    if (o.interactive) {
      canvas.addEventListener("pointerenter", () => { hovered = true; });
      canvas.addEventListener("pointerleave", () => { hovered = false; if (needsFrame()) wake(); });

      let dragDist = 0;
      let lastDragT = 0;
      let downPos = null;
      d3.select(canvas).call(
        d3.drag()
          .on("start", e => {
            dragging = true;
            dragDist = 0;
            vel = [0, 0];
            focusAnim = null;
            enterAnim = null;
            lastDragT = performance.now();
            downPos = [e.sourceEvent.clientX, e.sourceEvent.clientY];
            canvas.style.cursor = "grabbing";
          })
          .on("drag", e => {
            const now = performance.now();
            const dt = Math.max(8, now - lastDragT);
            lastDragT = now;
            const dLon = e.dx * 0.3;
            const dLat = -e.dy * 0.3;
            dragDist += Math.hypot(e.dx, e.dy);
            rot[0] += dLon;
            rot[1] = Math.max(-60, Math.min(60, rot[1] + dLat));
            if (!isReduced()) {
              vel[0] = (dLon / dt) * 16.667;
              vel[1] = (dLat / dt) * 16.667;
            }
            draw(now);
            emitMove();
          })
          .on("end", e => {
            dragging = false;
            canvas.style.cursor = "";
            const isTouch = e.sourceEvent && e.sourceEvent.pointerType === "touch";
            if (dragDist < 5 && downPos) {
              vel = [0, 0];
              const hit = hitTest(downPos[0], downPos[1], isTouch ? 16 : 10);
              for (const fn of selectHandlers) fn(hit);
            }
            draw(performance.now());
            emitMove();
            if (needsFrame()) wake();
          })
      );
    }

    return {
      redraw: () => { draw(performance.now()); emitMove(); },
      resize: () => { size(); draw(performance.now()); emitMove(); },
      setColors(next, ms = 240) {
        if (!ms || isReduced() || isShot) {
          colorAnim = null;
          Object.assign(c, next);
          draw(performance.now());
          return;
        }
        const interps = {};
        const target = Object.assign({}, c, next);
        for (const k of Object.keys(next)) {
          const nv = next[k];
          const ov = c[k];
          if (Array.isArray(nv) && Array.isArray(ov) && nv.length === ov.length) {
            interps[k] = nv.map((col, idx) => d3.interpolateRgb(resolveColor(ov[idx]), resolveColor(col)));
          } else if (typeof nv === "string" && typeof ov === "string") {
            interps[k] = d3.interpolateRgb(resolveColor(ov), resolveColor(nv));
          } else {
            c[k] = nv;
          }
        }
        colorAnim = { start: 0, dur: ms, interps, target };
        wake();
      },
      select(id) {
        o.selected = id;
        draw(performance.now());
        if (needsFrame()) wake();
      },
      focusOn(id, ms = 900, cb) {
        const s = o.markers.find(x => x.id === id);
        if (!s) return;
        o.selected = id;
        vel = [0, 0];
        enterAnim = null;
        const targetLat = Math.max(-60, Math.min(60, s.lat));
        if (isReduced() || isShot || ms <= 0) {
          focusAnim = null;
          rot = [-s.lon, -targetLat];
          draw(performance.now());
          emitMove();
          if (cb) cb();
          return;
        }
        const fromCenter = [-rot[0], -rot[1]];
        const toCenter = [s.lon, targetLat];
        focusAnim = { start: 0, dur: ms, interp: d3.geoInterpolate(fromCenter, toCenter), cb };
        wake();
      },
      pulse(id, status) {
        if (isReduced()) return;
        pulses.push({ id, status, start: 0, dur: 1200 });
        wake();
      },
      pause() { paused = true; },
      resume() { paused = false; if (needsFrame()) wake(); },
      onSelect(cb) { if (cb) selectHandlers.push(cb); },
      onMove(cb) { if (cb) moveHandlers.push(cb); },
      hitTest,
      getRotation: () => rot.slice(),
      project(lon, lat) {
        proj.rotate([rot[0], rot[1], o.tilt]);
        return d3.geoDistance([lon, lat], [-rot[0], -rot[1]]) < Math.PI / 2 ? proj([lon, lat]) : null;
      },
    };
  };
})();
