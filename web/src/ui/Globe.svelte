<script>
  import { untrack } from "svelte";
  import { geo } from "../lib/geo.svelte.js";
  import Segm from "./Segm.svelte";
  import Icon from "./Icon.svelte";
  import { app, data, serverById } from "../lib/store.svelte.js";
  import { alertsOf, statusOf } from "../lib/alerts.svelte.js";
  import { GM, syncMarkers } from "../lib/place.js";
  import { fmt, t } from "../lib/i18n.svelte.js";
  import { cssVar, isMobile, pctOf } from "../lib/util.js";
  import { flagFont, loadFlags } from "../lib/flags.js";

  let { paused = false, onpick, onshell } = $props();
  let canvas;
  let globe = $state.raw(null);
  let shown = $state(false);
  let open = $state(false);
  let pos = $state({ left: 0, top: 0, right: true });
  const I = $derived(fmt());
  const sel = $derived(app.selected && app.unlocked ? serverById(app.selected) : null);
  const snap = $derived.by(() => {
    if (!sel) return null;
    const L = app.live[sel.id];
    if (L) L.tick;
    const D = data.get(sel.id);
    return D ? D.snap : null;
  });
  const rows = $derived(!snap ? [] : [["CPU", snap.cpu.total.pct], [t("k.memory"), pctOf(snap.mem.used, snap.mem.total)], [t("k.disk"), pctOf(snap.storage.summary.used, snap.storage.summary.total)]]);

  const colors = () => ({
    sphere: [cssVar("--globe-sphere-1"), cssVar("--globe-sphere-2"), cssVar("--globe-sphere-3")], sphereEdge: cssVar("--globe-edge"), dot: cssVar("--globe-dot"),
    ok: cssVar("--globe-marker"), warn: cssVar("--warn"), down: cssVar("--down"), selected: cssVar("--accent"), halo: false,
    markerRing: cssVar("--bg"), label: cssVar("--ink"), labelBg: cssVar("--bg"), shade: cssVar("--globe-shade"),
  });

  function place() {
    const m = GM.find(x => x.id === app.selected);
    const p = m && globe.project(m.lon, m.lat);
    if (!p) return (open = false);
    const r = canvas.getBoundingClientRect();
    const px = r.left + p[0];
    const py = r.top + p[1];
    const right = px + 310 < innerWidth - 24;
    pos = { left: right ? px + 30 : px - 280, top: Math.max(70, Math.min(innerHeight - 200, py - 22)), right };
  }

  function start() {
    const mobile = isMobile();
    const made = window.createGlobe(canvas, {
      style: "dots", markers: GM, arcs: false, labels: mobile ? false : "all", selected: null, labelFont: '500 11px ' + flagFont() + '"JetBrains Mono", monospace',
      colors: colors(), rotate: [-122, -22], scale: mobile ? 0.48 : 0.44, dotCount: mobile ? 40000 : 70000, dotSize: mobile ? 1.3 : 1.6, enterDelta: 25, enterDuration: 600,
    });
    globe = made;
    loadFlags(() => globe && globe.redraw());
    performance.mark("orbit:globe");
    globe.onSelect(hit => {
      if (!app.unlocked) return;
      if (isMobile()) return hit && onpick(hit.id);
      app.selected = hit ? hit.id : null;
    });
    globe.onMove(() => open && place());
    const recolor = () => globe.setColors(colors(), 240);
    document.addEventListener("orbit:accent", recolor);
    const ro = new ResizeObserver(() => canvas.clientWidth > 0 && globe.resize());
    ro.observe(canvas);
    requestAnimationFrame(() => (shown = true));
    return () => {
      ro.disconnect();
      document.removeEventListener("orbit:accent", recolor);
    };
  }

  const ready = $derived(geo.ready && !!app.me);

  $effect(() => {
    if (!ready) return;
    let stop = null;
    let timer = 0;
    const id = requestAnimationFrame(() => (timer = setTimeout(() => (stop = untrack(start)), 80)));
    return () => {
      cancelAnimationFrame(id);
      clearTimeout(timer);
      if (stop) stop();
    };
  });

  $effect(() => {
    syncMarkers();
    if (globe) globe.redraw();
  });

  $effect(() => {
    if (!globe) return;
    if (paused) return globe.pause();
    const id = setTimeout(() => {
      globe.resume();
      globe.redraw();
    }, 340);
    return () => clearTimeout(id);
  });

  $effect(() => {
    const id = app.focus;
    if (id && globe && !paused && !app.selected) {
      syncMarkers();
      globe.focusOn(id);
    }
  });

  $effect(() => {
    const id = app.selected;
    if (!globe) return;
    open = false;
    if (!id || !GM.some(m => m.id === id)) return globe.select(null);
    globe.focusOn(id, 900, () => {
      if (app.selected !== id) return;
      globe.select(id);
      place();
      open = true;
    });
  });
</script>

<div class="gwrap"><i class="gph" class:out={shown}></i><canvas id="globe" class="m-globe-enter" class:m-in={shown} bind:this={canvas}></canvas></div>

{#if sel && !paused}
  <div class="callout" class:from-left={pos.right} class:from-right={!pos.right} class:m-open={open} id="callout" style="left:{pos.left}px;top:{pos.top}px">
    <svg class="callout-stem" viewBox="0 0 28 2"><line x1="0" y1="1" x2="28" y2="1" /></svg>
    <div class="card-h"><i class="dot {statusOf(sel)}" style="align-self:center"></i><h3>{sel.name || sel.host}</h3><span class="m">{sel.loc ? sel.loc.city : ""}</span></div>
    {#if alertsOf(sel)[0]}<div class="lrow note" style="color:var(--{alertsOf(sel)[0].level})">{alertsOf(sel)[0].text}</div>{/if}
    {#each rows as [k, v]}
      <div class="lrow" class:warn={v > 85}><span class="n" style="color:var(--ink-2)">{k}</span><Segm {v} cls={v > 85 ? "warn" : ""} /><span class="v" style="width:44px">{I.pct(v)}</span></div>
    {/each}
    <div class="cbtns">
      <button type="button" class="btn btn-line btn-sm" onclick={() => onshell(sel.id)}><Icon name="terminal" size={13} />{t("shell")}</button>
      <button type="button" class="btn btn-secondary btn-sm" id="c-det" onclick={() => onpick(sel.id)}>{t("o.details")}</button>
    </div>
  </div>
{/if}

{#if app.unlocked && !paused}
  <div class="legend only-d" id="legend">
    <span><i class="dot" style="background:var(--globe-marker);margin-right:6px"></i>{t("o.healthy")}</span>
    <span><i class="dot warn" style="margin-right:6px"></i>{t("o.warning")}</span>
    <span><i class="dot down" style="margin-right:6px"></i>{t("o.offline")}</span>
  </div>
{/if}
