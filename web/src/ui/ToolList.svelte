<script>
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import Hist from "./Hist.svelte";
  import Segm from "./Segm.svelte";
  import { adapt } from "../lib/adapt.js";
  import { fmt, t } from "../lib/i18n.svelte.js";
  import { pctOf } from "../lib/util.js";
  import { kubeSummary, loadView, viewOf } from "../lib/view.svelte.js";
  import { toolTiles, toolsOpened } from "#mode";
  import { hist } from "../lib/configs.svelte.js";

  let { server, onopen, onplan = null } = $props();
  const I = $derived(fmt());
  const x = $derived(adapt(server));
  const seen = kind => {
    const v = viewOf(server.id, kind);
    return v && v.data ? v.data : null;
  };

  $effect(() => {
    untrack(() => {
      for (const kind of ["ports", "jobs", "security"]) if (!seen(kind)) loadView(server.id, kind);
      if (!seen("sites")) loadView(server.id, "sites");
      if (!seen("firewall")) loadView(server.id, "firewall");
      if (x && x.h.kube && !seen("k8s")) loadView(server.id, "k8s");
    });
  });

  let wbusy = $state(false);

  async function flip(toggle) {
    if (wbusy) return;
    wbusy = true;
    await toggle.flip();
    wbusy = false;
  }

  $effect(() => {
    untrack(() => toolsOpened());
  });

  const tiles = $derived.by(() => {
    if (!x) return [];
    const out = [];
    const add = (kind, title, o) => out.push({ kind, title, value: null, sub: "", cls: "", hist: null, meter: null, wide: false, ...o });
    add("cpu", "s.cpu", { value: I.pct(x.c.total.pct, 1), sub: `${t("load", { v: I.num(x.c.load[0] || 0, 1) })} · ${t("cores", { n: x.h.cores })}`, hist: x.hist.cpu });
    add("mem", "s.mem", { value: I.pct(x.memP), sub: `${I.size(x.m.used)} / ${I.size(x.m.total)}`, hist: x.hist.mem });
    if (x.hot) add("sen", "s.temps", { value: `${I.num(x.hot.c, 1)} °C`, sub: `${x.hot.short} · ${t("below", { n: Math.round(x.hot.gap) })}`, meter: pctOf(x.hot.c - 20, x.hot.limit - 20), cls: x.hot.status });
    const full = [...x.fs].filter(f => f.size > 0).sort((a, b) => b.pct - a.pct)[0];
    add("fs", "s.fs", full ? { value: I.pct(full.pct), sub: full.mount, meter: full.pct, cls: full.pct > 85 ? "warn" : "" } : { value: I.num(x.fs.length) });
    if (x.datasetCount) add("ds", "s.ds", { value: I.num(x.datasetCount), sub: x.pools.map(p => p.name).join(" · "), cls: x.poolBad ? "warn" : "" });
    const up = x.ifaces.filter(f => f.state === "up").length;
    add("ifs", "s.ifaces", { value: `${up}/${x.ifaces.length}`, sub: `↓ ${I.size(x.net.rx_bps, true)} ↑ ${I.size(x.net.tx_bps, true)}` });
    add("proc", "s.procs", { value: I.num(x.procs.count), sub: x.top[0] ? x.top[0].comm : "" });
    if (x.sv) add("svc", "s.svc", { value: I.num(x.sv.failed.length), sub: x.sv.failed.length ? x.sv.failed.slice(0, 2).map(u => u.unit.replace(/\.service$/, "")).join(" · ") : t("allrun"), cls: x.sv.failed.length ? "warn" : "" });
    if (x.ctn.length || x.cap("containers.docker")) add("ctn", "s.ctn", { value: `${x.ctnUp}/${x.ctn.length}`, meter: x.ctn.length ? pctOf(x.ctnUp, x.ctn.length) : null, cls: x.ctnUp < x.ctn.length ? "warn" : "" });
    if (x.h.kube) {
      const ks = kubeSummary(seen("k8s"));
      add("k8s", "s.k8s", ks ? { value: `${ks.running}/${ks.pods}`, sub: `${ks.nodesReady}/${ks.nodes} ${t("k8.nodes")}`, cls: ks.bad.length ? "warn" : "" } : {});
    }
    const ports = seen("ports");
    add("ports", "s.ports", ports ? { value: I.num(ports.ports.length), sub: `${ports.ports.filter(p => p.scope === "all").length} ${t("pt.all")}` } : {});
    add("logs", "s.logs", {});
    const sec = seen("security");
    const urgent = sec ? sec.upgrades.filter(u => u.security).length : 0;
    add("sec", "s.sec", sec && sec.apt ? { value: I.num(sec.upgrades.length), sub: t("sc.updv", { n: sec.upgrades.length, m: urgent }), cls: urgent ? "warn" : "" } : {});
    const jobs = seen("jobs");
    add("jobs", "s.jobs", jobs ? { value: I.num(jobs.jobs.length) } : {});
    const sites = seen("sites");
    const soon = sites && sites.soonest;
    const soonDays = soon && soon.days != null ? (soon.days < 0 ? t("st.expired") : new Intl.NumberFormat(I.lang, { style: "unit", unit: "day", unitDisplay: "long" }).format(soon.days)) : "";
    add("sites", "s.sites", sites ? (sites.error && !sites.sites.length ? { sub: sites.error === "absent" ? t("st.absent") : t("st.needroot") } : { value: I.num(sites.sites.length), sub: soon ? `${soon.name} · ${soonDays}` : "", cls: soon && soon.level !== "ok" ? soon.level : "" }) : {});
    const fwall = seen("firewall");
    if (fwall) add("fw", "s.fw", { value: t("fw.st." + fwall.state), sub: `${fwall.backend || t("fw.none")} · ${fwall.readable ? t("fw.opn", { n: fwall.open }) : `${fwall.listen.length} ${t("pt.all")}`}` });
    else add("fw", "s.fw", {});
    const kept = server.cfg && server.cfg.f ? Object.keys(server.cfg.f).length : 0;
    const lastAt = Math.max(0, ...Object.values((hist[server.id] && hist[server.id].files) || {}).map(l => (l[0] ? l[0].at : 0)));
    add("configs", "cfs.title", kept ? { value: I.num(kept), sub: lastAt ? new Intl.DateTimeFormat(window.LOCALES[I.lang].intl, { dateStyle: "medium", timeStyle: "short" }).format(lastAt) : "" } : {});
    for (const e of toolTiles(server, onplan)) add(e.kind, e.title, e);
    return out;
  });
</script>

<div class="card-h thead"><h3>{t("tl.title")}</h3><span class="m">{server.name || server.host}</span></div>
<div class="tiles" id="tlist">
  {#each tiles as i (i.kind)}
    {#if i.toggle}
      <div class="card tile wide sw {i.cls}" data-kind={i.kind}>
        <button type="button" class="open" onclick={i.open}><small>{t(i.title)}</small><span>{i.sub}</span></button>
        <button type="button" class="tg" class:on={i.toggle.on} class:m-busy={wbusy} id={i.toggle.id} role="switch" aria-checked={i.toggle.on} aria-label={t(i.toggle.label)} onclick={() => flip(i.toggle)}><i></i></button>
      </div>
    {:else}
    <button type="button" class="card tile {i.cls}" class:wide={i.wide} data-kind={i.kind} onclick={() => (i.open ? i.open() : onopen(i.kind))}>
      {#if i.hist}<Hist vals={i.hist} />{/if}
      <small>{t(i.title)}</small>
      {#if i.value != null}<b>{i.value}</b>{:else}<b class="go"><Icon name="chevron" size={16} sw={2} /></b>{/if}
      {#if i.meter != null}<Segm v={i.meter} cls={i.cls} />{/if}
      <span>{i.sub}</span>
    </button>
    {/if}
  {/each}
</div>

<style>
  .thead { padding: 2px 4px 10px; }
  .tiles { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 6px; }
  .tile { position: relative; overflow: hidden; min-width: 0; min-height: 96px; padding: 12px 14px; display: grid; align-content: start; justify-items: start; gap: 3px; text-align: left; cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .tile:active { background: var(--fill); }
  .tile.sw { cursor: default; padding: 0 14px 0 0; }
  .tile.sw .open { display: grid; gap: 3px; justify-items: start; text-align: left; padding: 12px 14px; min-width: 0; cursor: pointer; }
  .tile.wide { grid-column: 1 / -1; min-height: 0; grid-template-columns: minmax(0, 1fr) auto; align-items: center; }
  .tile > :global(*) { position: relative; }
  .tile > :global(.hist) { position: absolute; }
  .tile small { font-size: var(--text-label); color: var(--ink-2); white-space: nowrap; }
  .tile b { font-size: 24px; font-weight: var(--weight-figure); letter-spacing: -0.04em; line-height: 1.15; white-space: nowrap; }
  .tile b.go { color: var(--ink-3); display: inline-flex; height: 28px; align-items: center; }
  .tile span { max-width: 100%; font-size: 11px; color: var(--ink-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tile.warn b { color: var(--warn); }
  .tile.down b, .tile.down span { color: var(--down); }
  .tile.wide b { grid-column: 2; grid-row: 1 / span 2; }
  .tile.wide span:empty { display: none; }
</style>
