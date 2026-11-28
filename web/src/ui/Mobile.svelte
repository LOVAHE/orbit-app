<script>
  import Flip from "./Flip.svelte";
  import Hist from "./Hist.svelte";
  import Lrow from "./Lrow.svelte";
  import { t, fmt } from "../lib/i18n.svelte.js";
  import { deg, joinDot } from "../lib/adapt.js";
  import { pctOf } from "../lib/util.js";
  import { rise } from "./motion.js";
  import Icon from "./Icon.svelte";
  import { kubeSummary } from "../lib/view.svelte.js";

  let { x, kube, onmore } = $props();
  const I = $derived(fmt());
  const c = $derived(x.c);
  const m = $derived(x.m);
  const net = $derived(x.net);
  const th = $derived(x.th);
  const st = $derived(x.st);
  const rx = $derived(I.bytes(net.rx_bps, true));
  const ks = $derived(kubeSummary(kube));
  const list = $derived(["temps", "svc", "procs", "net2", "sto", "ctn", "k8s"].filter(k => (k === "temps" ? x.hot : k === "procs" ? x.top.length : k === "svc" ? x.sv && x.sv.failed.length : k === "ctn" ? x.ctn.length : k === "k8s" ? x.h.kube : true)));
  const ix = k => String(list.indexOf(k) + 1).padStart(2, "0");
  const fsRows = $derived(x.pools.length ? x.fs.filter(f => f.network).slice(0, 2) : x.fs.slice(0, 4));
</script>

{#snippet face(label, vals, a, b, cls, num, unit)}
  <div class="vital {cls}"><Hist {vals} /><span class="lb">{label}</span><span class="nm">{num}<em>{unit}</em></span><span class="sb"><b>{a}</b><br /><span class:wt={cls === "bad"}>{b}</span></span></div>
{/snippet}

{#snippet rearFace(label, headline, cells)}
  <div class="vital back"><span class="lb">{label}</span><span class="bd"><span class="hl">{headline}</span><span class="cells">{#each cells as [k, v]}<span><b>{v}</b><i>{k}</i></span>{/each}</span></span></div>
{/snippet}

{#snippet card(n, title, meta, cls, body, isBack, more)}
  <section class="card" class:back={isBack}><div class="card-h"><span class="ix">{n}</span><h3>{title}</h3><span class="m {cls}">{meta}</span>{#if more}<button type="button" class="xp" aria-label={t("more.open")} data-more={more} onclick={() => onmore(more)}><Icon name="expand" size={13} sw={2} /></button>{/if}</div>{@render body()}</section>
{/snippet}

<Flip id="cpu" delay={20}>
  {#snippet front()}{@render face(t("v.cpu"), x.hist.cpu, t("load", { v: I.num(c.load[0] || 0, 1) }), t("cores", { n: x.h.cores }), x.status === "ok" ? "" : x.status, I.num(c.total.pct, 1), "%")}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.cpu"), joinDot([x.cpuModel, `${x.h.cores}C/${x.h.threads}T`, x.ghz]), [[t("k.user"), I.pct(c.total.user)], [t("k.system"), I.pct(c.total.system)], [t("k.iowait"), I.pct(c.total.iowait, 1)], [t("k.steal"), I.pct(c.total.steal, 1)]])}{/snippet}
</Flip>
<Flip id="mem" delay={45}>
  {#snippet front()}{@render face(t("v.mem"), x.hist.mem, I.size(m.used), t("of", { v: I.size(m.total) }), "", I.num(x.memP), "%")}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.mem"), t("b.mem", { v: I.size(m.total), s: I.size(m.swap_total) }), [[t("k.used"), I.size(m.used)], m.arc ? [t("k.arc"), I.size(m.arc.size)] : [t("k.free"), I.size(m.available)], [t("k.cache"), I.size(m.cache)], [t("k.swap"), I.size(m.swap_used)]])}{/snippet}
</Flip>
<Flip id="net" delay={70}>
  {#snippet front()}{@render face(t("v.net"), x.hist.rx, "↑ " + I.size(net.tx_bps, true), t("conn", { n: I.num(th.curr_estab) }), "", rx.n, rx.u)}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.net"), x.nicLine || t("ifaces", { n: x.ifaces.length }), [[t("k.rxboot"), I.size(net.rx_total)], [t("k.txboot"), I.size(net.tx_total)], [t("k.retrans"), I.pct(th.retrans_rate_1m, 2)], [t("k.inbound"), I.num(th.passive_opens_rate, 1) + "/s"]])}{/snippet}
</Flip>
<Flip id="dsk" delay={95}>
  {#snippet front()}{@render face(t("v.dsk"), x.hist.dsk, t("free", { v: I.size(st.summary.free) }), x.poolBad ? t("degraded", { name: x.poolBad.name }) : t("healthy"), x.poolBad ? "bad" : "", I.num(x.stoP), "%")}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.dsk"), x.models || t("ndisks", { n: st.summary.disks }), [[t("k.read"), I.size(x.ioR, true)], [t("k.write"), I.size(x.ioW, true)], [t("k.disks"), st.summary.disks], [t("k.pools"), st.summary.pools]])}{/snippet}
</Flip>

{#snippet hdr(a, b)}<div class="lrow hdr"><span class="n"></span><span class="v">{a}</span><span class="v2">{b}</span></div>{/snippet}

{#snippet tempsBody()}{#each x.hottest.slice(0, 4) as s}<Lrow n={s.short} p={pctOf(s.c - 20, s.limit - 20)} v={I.num(s.c, 1) + " °C"} cls={s.status} />{/each}{/snippet}
{#snippet fansBody()}{#each x.fans as f}<Lrow n={f.name} sub={f.where} v={I.num(f.rpm)} v2={t("rpm")} />{/each}{#if x.hiddenTemps}<div class="lrow note">{t("hidden", { n: x.hiddenTemps })}</div>{/if}{/snippet}
{#snippet svcBody()}{#each x.sv.failed.slice(0, 8) as u}<Lrow n={u.unit} v={u.sub || ""} cls="down" dot="down" />{/each}{/snippet}
{#snippet procBody()}{@render hdr(t("c.cpu"), t("c.mem"))}{#each x.top.slice(0, 5) as p}<Lrow n={p.comm} sub={p.user} v={I.num(p.cpu)} v2={I.size(p.rss)} />{/each}{/snippet}
{#snippet memBody()}{@render hdr(t("c.mem"), "%")}{#each x.byMem.slice(0, 5) as p}<Lrow n={p.comm} sub={p.user} v={I.size(p.rss)} v2={I.num(p.mem, 1)} />{/each}{/snippet}
{#snippet netBody()}{@render hdr(t("c.in"), t("c.out"))}{#each x.ifsTop as f}<Lrow n={f.name} sub={f.addrs[0].addr} v={I.size(f.rx_bps)} v2={I.size(f.tx_bps)} />{/each}{/snippet}
{#snippet connBody()}
  <div class="figs4">{#each [[t("k.retrans"), I.pct(th.retrans_rate_1m, 2)], [t("f.estab"), I.num(th.curr_estab)], [t("k.inbound"), I.num(th.passive_opens_rate, 1) + "/s"], [t("f.failed"), I.num(th.attempt_fails_rate, 1) + "/s"]] as [k, v]}<div><b>{v}</b><i>{k}</i></div>{/each}</div>
{/snippet}
{#snippet stoBody()}
  {#each x.pools as p}<Lrow n={p.name} sub={p.health === "ONLINE" ? t("healthy") : t("errors", { n: p.errors })} p={p.cap} v={I.size(p.usable_used)} cls={p.health === "ONLINE" ? "" : "warn"} />{/each}
  {#each fsRows as f}<Lrow n={f.mount} sub={f.fs_type} p={f.pct} v={I.size(f.used)} cls={f.pct> 85 ? "warn" : ""} />{/each}
{/snippet}
{#snippet ctnBody()}{#each x.ctn.slice(0, 5) as k}<Lrow n={k.name} sub={k.image} v={k.state} dot={k.state === "running" ? "ok" : "idle"} />{/each}{/snippet}
{#snippet kubeBody()}
  {#if ks}
    <div class="figs4">{#each [[t("k8.nodes"), `${ks.nodesReady}/${ks.nodes}`], [t("k8.pods"), `${ks.running}/${ks.pods}`], [t("k8.problems"), ks.bad.length], [t("c.restarts"), I.num(ks.restarts)]] as [k, v]}<div><b>{v}</b><i>{k}</i></div>{/each}</div>
    {#each ks.bad.slice(0, 4) as p}<Lrow n={p.name} sub={p.ns} v={p.status} dot={p.level} cls={p.level} />{/each}
  {:else if kube && kube.error}
    <div class="lrow note">{kube.error === "absent" ? t("k8.absent") : kube.error}</div>
  {/if}
{/snippet}
{#snippet diskBody()}{#each st.devices.slice(0, 4) as v}<Lrow n={v.name} sub={v.model || ""} v={deg(v.temp, " °C")} v2={I.size(v.size)} />{/each}{/snippet}

{#if x.hot}
  {#if x.fans.length}
    <Flip id="temps" delay={120}>
      {#snippet front()}{@render card(ix("temps"), t("s.temps"), t("below", { n: Math.round(x.hot.gap) }), x.hot.status, tempsBody, false, "sen")}{/snippet}
      {#snippet rear()}{@render card(ix("temps"), t("s.fans"), "", "", fansBody, true, "sen")}{/snippet}
    </Flip>
  {:else}
    <div in:rise={{ delay: 120 }}>{@render card(ix("temps"), t("s.temps"), t("below", { n: Math.round(x.hot.gap) }), x.hot.status, tempsBody, false, "sen")}</div>
  {/if}
{/if}
{#if x.sv && x.sv.failed.length}
  <div in:rise={{ delay: 135 }}>{@render card(ix("svc"), t("s.svc"), t("nfailed", { n: x.sv.failed.length }), "down", svcBody, false, "svc")}</div>
{/if}
{#if x.top.length}
  <Flip id="procs" delay={145}>
    {#snippet front()}{@render card(ix("procs"), t("s.procs"), t("running", { n: I.num(x.procs.count) }), "", procBody, false, "proc")}{/snippet}
    {#snippet rear()}{@render card(ix("procs"), t("s.bymem"), t("threads", { n: I.num(x.procs.threads) }), "", memBody, true, "proc")}{/snippet}
  </Flip>
{/if}
<Flip id="net2" delay={170}>
  {#snippet front()}{@render card(ix("net2"), t("s.net"), t("ifaces", { n: x.ifaces.length }), "", netBody, false, "ifs")}{/snippet}
  {#snippet rear()}{@render card(ix("net2"), t("s.conns"), "", "", connBody, true)}{/snippet}
</Flip>
{#if st.devices.length}
  <Flip id="sto" delay={195}>
    {#snippet front()}{@render card(ix("sto"), t("s.sto"), x.poolBad ? t("degraded", { name: x.poolBad.name }) : t("free", { v: I.size(st.summary.free) }), x.poolBad ? "warn" : "", stoBody, false, "fs")}{/snippet}
    {#snippet rear()}{@render card(ix("sto"), t("s.disks"), t("ndisks", { n: st.devices.length }), "", diskBody, true)}{/snippet}
  </Flip>
{:else}
  <div in:rise={{ delay: 195 }}>{@render card(ix("sto"), t("s.sto"), t("free", { v: I.size(st.summary.free) }), "", stoBody, false, "fs")}</div>
{/if}
{#if x.ctn.length}
  <div in:rise={{ delay: 215 }} id="mctn">{@render card(ix("ctn"), t("s.ctn"), `${x.ctnUp} / ${x.ctn.length}`, "", ctnBody, false, "ctn")}</div>
{/if}
{#if x.h.kube}
  <div in:rise={{ delay: 235 }} id="mk8s">{@render card(ix("k8s"), t("s.k8s"), ks ? t("k8.ready", { a: ks.nodesReady, b: ks.nodes }) : "", ks && ks.nodesReady < ks.nodes ? "warn" : "", kubeBody, false, "k8s")}</div>
{/if}

<style>
  .wt { color: var(--warn); }
</style>
