<script>
  import Cell from "./Cell.svelte";
  import Hist from "./Hist.svelte";
  import Segm from "./Segm.svelte";
  import Kv from "./Kv.svelte";
  import Lrow from "./Lrow.svelte";
  import Icon from "./Icon.svelte";
  import { t, fmt } from "../lib/i18n.svelte.js";
  import { deg, joinDot } from "../lib/adapt.js";
  import { pctOf } from "../lib/util.js";

  let { x, lay, onmore } = $props();
  const I = $derived(fmt());
  const c = $derived(x.c);
  const m = $derived(x.m);
  const net = $derived(x.net);
  const th = $derived(x.th);
  const st = $derived(x.st);
  const g = $derived(x.g);
  const vn = $derived(x.net.vnstat);
  const cpuParts = $derived([[t("k.user"), c.total.user, 0], [t("k.system"), c.total.system, 0], [t("k.iowait"), c.total.iowait, 1], [t("k.steal"), c.total.steal, 1]]);
  const memRows = $derived([[t("k.used"), m.used, m.total], [t("k.arc"), m.arc ? m.arc.size : 0, m.total], [t("k.cache"), m.cache, m.total], [t("k.free"), m.available, m.total], [t("k.swap"), m.swap_used, m.swap_total]]);
  const gpuRows = $derived(!g ? [] : [
    [t("g.usage"), g.util, I.pct(g.util)],
    g.vram_total ? [t("g.vram"), pctOf(g.vram_used, g.vram_total), `${I.num(g.vram_used / 2 ** 30, 1)} / ${I.size(g.vram_total)}`] : null,
    g.temp != null ? [t("g.temp"), pctOf(g.temp - 20, 70), `${Math.round(g.temp)} °C`] : null,
    g.power_w != null ? [t("g.power"), g.power_cap_w ? pctOf(g.power_w, g.power_cap_w) : 0, g.power_cap_w ? `${I.num(g.power_w, 1)} / ${g.power_cap_w} W` : `${I.num(g.power_w, 1)} W`] : null,
  ].filter(Boolean));
</script>

{#snippet procTable(rows)}
  <table class="dt">
    <thead><tr><th class="w-n r">{t("c.cpu")}</th><th class="w-nn r">{t("c.mem")}</th><th class="w-u">{t("c.user")}</th><th>{t("c.cmd")}</th><th class="w-dev r">{t("c.time")}</th></tr></thead>
    <tbody>
      {#each rows as p}
        <tr><td class="r">{I.num(p.cpu, 1)}</td><td class="r">{I.size(p.rss)}</td><td class="dim">{p.user}</td><td class="cmd"><b>{p.comm}</b><span>{p.args.replace(/^\S+\s?/, "")}</span></td><td class="r dim">{I.dur(p.time_s)}</td></tr>
      {/each}
    </tbody>
  </table>
{/snippet}

<Cell id="cpu" span={lay.span.cpu} n={lay.ix.cpu} title={t("s.cpu")} meta={joinDot([t("cores", { n: x.h.cores }), x.ghz, x.cpuW != null ? `${I.num(x.cpuW, 1)} W` : ""])} rearTitle={x.cpuModel} rearMeta={`${x.h.cores}C/${x.h.threads}T`} onmore={() => onmore("cpu")}>
  <Hist vals={x.hist.cpu} />
  <div class="vrow"><div class="dnum"><span id="cpu-n">{I.num(c.total.pct, 1)}</span><em>%</em></div></div>
  <div class="cores">{#each c.cores as k}<i class:hot={k.pct>= 97} style="height:{Math.max(6, k.pct)}%"></i>{/each}</div>
  <Kv pairs={[[t("k.load"), c.load.map(v => I.num(v, 1)).join(" ")], [t("k.iowait"), I.pct(c.total.iowait, 1)], c.psi && [t("k.pressure"), I.pct(c.psi.some_avg10, 1)]]} />
  {#snippet rear()}
    {#each cpuParts as [k, v, d]}<Lrow n={k} p={v} v={I.pct(v, d)} />{/each}
    <div class="foot"><Kv pairs={[x.freq && ["GHz", I.num(x.freq, 2)], ["ctx/s", I.num(c.ctxt_rate)], ["irq/s", I.num(c.intr_rate)]]} /></div>
  {/snippet}
</Cell>

<Cell id="mem" span={lay.span.mem} n={lay.ix.mem} title={t("s.mem")} meta={`${I.size(m.total)} · ${t("k.swap")} ${I.size(m.swap_used)}`} rearTitle={t("s.mem")} rearMeta={t("b.mem", { v: I.size(m.total), s: I.size(m.swap_total) })} onmore={() => onmore("mem")}>
  <Hist vals={x.hist.mem} />
  <div class="vrow"><div class="dnum">{I.num(x.memP)}<em>% {t("pctused")}</em></div><div class="side">{t("avail", { v: I.size(m.available_incl_arc) })}</div></div>
  <div class="stack-bar">
    <i style="width:{pctOf(m.used, m.total).toFixed(2)}%;background:var(--accent)"></i>
    {#if m.arc}<i style="width:{pctOf(m.arc.size, m.total).toFixed(2)}%;background:var(--ink-2)"></i>{/if}
    <i style="width:{pctOf(m.cache, m.total).toFixed(2)}%;background:var(--ink-3)"></i>
    <i style="width:{pctOf(m.buffers, m.total).toFixed(2)}%;background:var(--fill-heavy)"></i>
  </div>
  <Kv pairs={[[t("k.used"), I.size(m.used)], m.arc && [t("k.arc"), I.size(m.arc.size)], [t("k.cache"), I.size(m.cache)], [t("k.free"), I.size(m.available)], m.psi && [t("k.pressure"), I.pct(m.psi.some_avg10, 2)]]} />
  {#snippet rear()}
    {#each memRows as [k, v, of]}<Lrow n={k} p={pctOf(v, of)} v={I.size(v)} />{/each}
  {/snippet}
</Cell>

{#snippet netRear()}
  {#if x.nic.nic_model}<div class="lrow note">{x.nic.nic_model}</div>{/if}
  <Lrow n={t("k.rxboot")} v={I.size(net.rx_total)} />
  <Lrow n={t("k.txboot")} v={I.size(net.tx_total)} />
  {#if vn}
    <Lrow n={`${t("thismonth")} ↓`} v={I.size(vn.this_month_rx)} />
    <Lrow n={`${t("thismonth")} ↑`} v={I.size(vn.this_month_tx)} />
  {/if}
{/snippet}

<Cell id="net" span={lay.span.net} n={lay.ix.net} title={t("s.net")} meta={vn ? `${t("thismonth")} ↓ ${I.size(vn.this_month_rx)} ↑ ${I.size(vn.this_month_tx)}` : `↓ ${I.size(net.rx_total)} ↑ ${I.size(net.tx_total)}`} rearTitle={x.nic ? x.nic.name : ""} rearMeta={x.nic ? joinDot([x.nicSpeed, x.nic.driver]) : ""} rear={x.nic ? netRear : null}>
  <Hist vals={x.hist.rx} />
  <div class="vrow"><div class="pair">
    <div class="dnum sm"><Icon name="arrowDown" size={13} sw={2} /><span id="rx-n">{I.size(net.rx_bps, true)}</span></div>
    <div class="dnum sm"><Icon name="arrowUp" size={13} sw={2} /><span id="tx-n">{I.size(net.tx_bps, true)}</span></div>
  </div></div>
  <div style="height:8px"></div>
  <Kv pairs={[[t("k.retrans"), I.pct(th.retrans_rate_1m, 2)], [t("f.estab"), I.num(th.curr_estab)], [t("k.inbound"), I.num(th.passive_opens_rate, 1) + "/s"], [t("k.outbound"), I.num(th.active_opens_rate, 1) + "/s"], [t("k.conntrack"), I.pct(pctOf(x.ct.count, x.ct.max))]]} />
</Cell>

<Cell id="sto" span={lay.span.sto} n={lay.ix.sto} title={t("s.sto")} meta={x.poolBad ? t("degraded", { name: x.poolBad.name }) : `${t("ndisks", { n: st.summary.disks })} · ${t("npools", { n: st.summary.pools })}`} metaCls={x.poolBad ? "warn" : ""} rearTitle={t("s.disks")} rearMeta={t("ndisks", { n: st.devices.length })}>
  <Hist vals={x.hist.dsk} />
  <div class="vrow"><div class="dnum">{I.num(x.stoP)}<em>% {t("pctused")}</em></div><div class="side">{t("freeof", { v: I.size(st.summary.free), t: I.size(st.summary.total) })}</div></div>
  <div class="plist">
    {#each x.pools as p}
      <span><i class="dot {p.health === 'ONLINE' ? 'ok' : 'warn'}" style="width:6px;height:6px;margin-right:6px;vertical-align:1px"></i>{p.name}</span><Segm v={p.cap} cls={p.cap> 80 ? "warn" : ""} /><span>{I.pct(p.cap)}</span>
    {/each}
    {#each x.vols as p (p.id)}
      <span data-vol={p.id}><i class="dot {p.bad ? 'warn' : 'ok'}" style="width:6px;height:6px;margin-right:6px;vertical-align:1px"></i>{p.name}<em class="vk">{p.kind}</em></span><Segm v={p.cap} cls={p.cap> 80 ? "warn" : ""} /><span>{I.pct(p.cap)}</span>
    {/each}
  </div>
  <Kv pairs={[[t("k.read"), I.size(x.ioR, true)], [t("k.write"), I.size(x.ioW, true)], [t("k.mounts"), st.summary.network_mounts]]} />
  {#snippet rear()}
    {#each st.devices.slice(0, 6) as v}<Lrow n={v.name} sub={v.model || ""} v={deg(v.temp, " °C")} v2={I.size(v.size)} />{/each}
  {/snippet}
</Cell>

{#snippet fanRows()}
  {#each x.fans as f}<Lrow n={f.name} sub={f.where} v={I.num(f.rpm)} v2={t("rpm")} />{/each}
  {#if x.hiddenTemps}<div class="lrow note">{t("hidden", { n: x.hiddenTemps })}</div>{/if}
{/snippet}

{#if lay.have.sen}
  <Cell id="sen" span={lay.span.sen} n={lay.ix.sen} title={t("s.temps")} meta={`${x.hot.short} · ${t("below", { n: Math.round(x.hot.gap) })}`} metaCls={x.hot.status} rearTitle={t("s.fans")} rear={x.fans.length ? fanRows : null} onmore={() => onmore("sen")}>
    {#each x.temps as s}
      <div class="srow"><span class="n">{s.label}<span>{s.chip || ""}</span></span><Segm v={pctOf(s.c - 20, s.limit - 20)} cls={s.status} /><span class="v {s.status}">{I.num(s.c, 1)} °C</span><span class="l">{Math.round(s.limit)}°</span></div>
    {/each}
  </Cell>
{/if}

{#if lay.have.gpu}
  <Cell id="gpu" span={lay.span.gpu} n={lay.ix.gpu} title={t("s.gpu")} meta={g.model.replace(/^NVIDIA | Generation$/g, "")}>
    {#each gpuRows as [k, v, s]}<div class="grow"><span class="k">{k}</span><Segm {v} /><span class="v">{s}</span></div>{/each}
    {#each g.procs || [] as p}<div class="grow"><span class="k dim">{p.pid}</span><span style="overflow:hidden;text-overflow:ellipsis">{p.name}</span><span class="v">{I.size(p.vram)}</span></div>{/each}
    <div class="foot"><Kv pairs={[g.clock_mhz != null && [t("g.clock"), g.clock_mhz + " MHz"], g.fan_pct != null && [t("g.fan"), I.pct(g.fan_pct)]]} /></div>
  </Cell>
{/if}

{#if lay.have.proc}
  <Cell id="proc" span={lay.span.proc} n={lay.ix.proc} title={t("s.procs")} meta={t("p.summary", { p: I.num(x.procs.count), t: I.num(x.procs.threads), z: x.procs.zombies })} rearTitle={t("s.bymem")} rearMeta={t("threads", { n: I.num(x.procs.threads) })} onmore={() => onmore("proc")}>
    {@render procTable(x.top.slice(0, 8))}
    {#snippet rear()}{@render procTable(x.byMem.slice(0, 8))}{/snippet}
  </Cell>
{/if}

<style>
  .vk { font-style: normal; color: var(--ink-3); margin-left: 6px; }
</style>
