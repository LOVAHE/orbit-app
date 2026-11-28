<script>
  import Flip from "./Flip.svelte";
  import Hist from "./Hist.svelte";
  import Segm from "./Segm.svelte";
  import Icon from "./Icon.svelte";
  import { app, data } from "../lib/store.svelte.js";
  import { alertsOf, downOf, statusOf } from "../lib/alerts.svelte.js";
  import { regionOf } from "../lib/place.js";
  import { fmt, t } from "../lib/i18n.svelte.js";
  import { isMobile, pctOf } from "../lib/util.js";
  import { rise } from "./motion.js";
  import { untrack } from "svelte";
  import { paceOf } from "../lib/view.svelte.js";

  let { onopen, onadd } = $props();
  const I = $derived(fmt());
  const servers = $derived(app.vault.servers);

  const snapOf = s => {
    const L = app.live[s.id];
    if (L) L.tick;
    const D = data.get(s.id);
    return D ? D.snap : null;
  };
  const stateOf = s => (app.live[s.id] ? app.live[s.id].state : "connecting");

  const pace = $derived(servers.length ? Math.min(...servers.map(s => paceOf(s.id, "fleet"))) : 2000);
  let beat = $state(0);
  $effect(() => {
    const id = setInterval(() => !document.hidden && beat++, pace);
    return () => clearInterval(id);
  });

  const fleet = $derived.by(() => {
    beat;
    servers.map(stateOf).join();
    return untrack(figures);
  });

  function figures() {
    const lives = servers.filter(s => stateOf(s) === "live" && snapOf(s));
    const down = servers.filter(s => downOf(s)).length;
    const warn = lives.filter(s => alertsOf(s).length).length;
    const snaps = lives.map(snapOf);
    const avg = pick => (snaps.length ? snaps.reduce((a, d) => a + pick(d), 0) / snaps.length : 0);
    const series = lives.map(s => data.get(s.id).cpu);
    const hist = series.length ? series[0].map((_, i) => series.reduce((a, c) => a + (c[i] || 0), 0) / series.length) : [];
    const lat = lives.map(s => app.live[s.id].latency).filter(v => v != null).sort((a, b) => a - b);
    return {
      online: lives.length, total: servers.length, down, warn, hist,
      cpu: avg(d => d.cpu.total.pct), mem: avg(d => pctOf(d.mem.used, d.mem.total)),
      rx: snaps.reduce((a, d) => a + d.net.rx_bps, 0), tx: snaps.reduce((a, d) => a + d.net.tx_bps, 0),
      latency: lat.length ? lat[Math.floor(lat.length / 2)] : null,
      busiest: lives.map(s => ({ s, cpu: snapOf(s).cpu.total.pct })).sort((a, b) => b.cpu - a.cpu).slice(0, 4),
    };
  }

  const attention = $derived.by(() => {
    const rows = [];
    for (const s of servers) for (const a of alertsOf(s)) rows.push({ s, a });
    return rows.sort((x, y) => (y.a.level === "down") - (x.a.level === "down"));
  });

  const regions = $derived.by(() => {
    const map = {};
    for (const s of servers) {
      if (!s.loc) continue;
      const k = regionOf(s.loc);
      const r = (map[k] = map[k] || { k, total: 0, ok: 0, bad: "" });
      const st = statusOf(s);
      r.total++;
      if (st === "ok" || st === "idle") r.ok++;
      else if (st === "down" || !r.bad) r.bad = st;
    }
    return Object.values(map).sort((a, b) => b.total - a.total);
  });

  function pick(s, el) {
    if (isMobile()) return onopen(s.id, el);
    app.selected = app.selected === s.id ? null : s.id;
  }
</script>

<Flip id="fleet" delay={40}>
  {#snippet front()}
    <div class="vital fleet" class:warn={fleet.down > 0}>
      <Hist vals={fleet.hist} /><span class="lb">{t("o.fleet")}</span>
      <span class="nm"><span class="on">{fleet.online}</span><span>/{fleet.total}</span></span>
      <span class="sb"><b>{I.pct(fleet.cpu, 1)}</b><br />{t("o.avgcpu")}</span>
    </div>
  {/snippet}
  {#snippet rear()}
    <div class="vital fleet back">
      <span class="lb">{t("o.fleet")}</span>
      <span class="bd">
        <span class="hl">{t("c.in")} {I.size(fleet.rx, true)} · {t("c.out")} {I.size(fleet.tx, true)}</span>
        <span class="cells">{#each [[t("o.healthy"), fleet.online - fleet.warn], [t("o.warning"), fleet.warn], [t("o.offline"), fleet.down], [t("o.avgcpu"), I.pct(fleet.cpu, 1)]] as [k, v]}<span><b>{v}</b><i>{k}</i></span>{/each}</span>
      </span>
    </div>
  {/snippet}
</Flip>

<div id="attn">
  {#if attention.length}
    <section class="card" in:rise>
      <div class="card-h"><span class="ix">01</span><h3>{t("o.attention")}</h3><span class="m {attention.some(r => r.a.level === 'down') ? 'down' : 'warn'}">{attention.length}</span></div>
      {#each attention.slice(0, 6) as r (r.s.id + r.a.k)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="lrow pick {r.a.level}" class:sel={app.selected === r.s.id} data-id={r.s.id} onclick={e => pick(r.s, e.currentTarget.querySelector("b"))}><span class="n"><i class="dot {r.a.level}" style="margin-right:9px"></i><b>{r.s.name || r.s.host}</b><i>{r.a.text}</i></span></div>
      {/each}
    </section>
  {/if}
</div>

{#if servers.length}
  <Flip id="load" delay={90}>
    {#snippet front()}
      <section class="card">
        <div class="card-h"><span class="ix">02</span><h3>{t("o.load")}</h3><span class="m"></span></div>
        <div class="figs4">
          {#each [[t("o.avgcpu"), I.pct(fleet.cpu, 1)], [t("k.memory"), I.pct(fleet.mem)], [t("o.traffic"), I.size(fleet.rx + fleet.tx, true)], [t("o.latency"), fleet.latency != null ? fleet.latency + " ms" : "—"]] as [k, v]}<div><b>{v}</b><i>{k}</i></div>{/each}
        </div>
      </section>
    {/snippet}
    {#snippet rear()}
      <section class="card back">
        <div class="card-h"><span class="ix">02</span><h3>{t("o.busiest")}</h3><span class="m">CPU</span></div>
        {#each fleet.busiest as b (b.s.id)}
          <div class="lrow" class:warn={b.cpu > 85}><span class="n">{b.s.name || b.s.host}<i>{b.s.loc ? b.s.loc.city : ""}</i></span><Segm v={b.cpu} cls={b.cpu > 85 ? "warn" : ""} /><span class="v">{I.pct(b.cpu)}</span></div>
        {/each}
      </section>
    {/snippet}
  </Flip>

  {#if regions.length}
    <section class="card" id="regions" in:rise={{ delay: 130 }}>
      <div class="card-h"><span class="ix">03</span><h3>{t("o.byregion")}</h3><span class="m">{t("o.nservers", { n: servers.length })}</span></div>
      {#each regions as r (r.k)}
        <div class="lrow {r.bad}"><span class="n">{#if r.bad}<i class="dot {r.bad}" style="margin-right:9px"></i>{/if}{t(r.k)}</span><Segm v={pctOf(r.ok, r.total)} cls={r.bad} /><span class="v">{r.ok}/{r.total}</span></div>
      {/each}
    </section>
  {/if}

  <section class="card" id="osrv" in:rise={{ delay: 170 }}>
    <div class="card-h"><span class="ix">04</span><h3>{t("t.servers")}</h3><span class="m">{fleet.online}/{fleet.total}</span></div>
    {#each servers as s (s.id)}
      {@const d = snapOf(s)}
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
      <div class="lrow pick" class:sel={app.selected === s.id} data-id={s.id} onclick={e => pick(s, e.currentTarget.querySelector("b"))}>
        <span class="n"><i class="dot {statusOf(s)}" style="margin-right:9px"></i><b>{s.name || s.host}</b><i>{s.loc ? s.loc.city : ""}</i></span>
        {#if d}<Segm v={d.cpu.total.pct} cls={d.cpu.total.pct > 85 ? "warn" : ""} /><span class="v">{I.pct(d.cpu.total.pct)}</span>{:else}<span class="v">—</span>{/if}
      </div>
    {/each}
  </section>
{:else}
  <section class="card addc" in:rise={{ delay: 90 }}><button type="button" class="btn btn-line m-press" onclick={onadd}><Icon name="plus" size={14} sw={2.2} />{t("add")}</button></section>
{/if}

<style>
  .nm .on { color: var(--ink); }
  .lrow b { font-weight: 500; }
  .lrow .v { width: 44px; }
</style>
