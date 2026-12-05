<script>
  import Flip from "./Flip.svelte";
  import Hist from "./Hist.svelte";
  import Lrow from "./Lrow.svelte";
  import Segm from "./Segm.svelte";
  import { t, fmt } from "../lib/i18n.svelte.js";
  import { deg, joinDot, layout } from "../lib/adapt.js";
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
  const sy = $derived(x.sy);
  const g = $derived(x.g);
  const vn = $derived(x.net.vnstat);
  const rx = $derived(I.bytes(net.rx_bps, true));
  const ks = $derived(kubeSummary(kube));
  const have = $derived(layout(x).have);
  const list = $derived(["sen", "gpu", "proc", "ifs", "tcp", "svc", "pool", "ds", "dev", "fs", "ctn", "k8s", "sys", "acc"].filter(k => have[k]));
  const ix = k => String(list.indexOf(k) + 1).padStart(2, "0");
  const dl = k => 110 + list.indexOf(k) * 15;
  const smart = $derived(x.cap("storage.smart"));
  const smartOn = $derived(st.devices.some(v => v.smart));
  const docker = $derived(x.cap("containers.docker"));
  const stText = v => (v === "ONLINE" ? t("st.online") : v === "DEGRADED" ? t("st.degraded") : String(v).toLowerCase());
  const sum = (a, k) => a.reduce((s, v) => s + v[k], 0);
  const svcRows = $derived(x.sv ? [...x.sv.failed.map(u => ({ ...u, bad: true })), ...x.sv.top].slice(0, 5) : []);
  const nicHead = $derived(x.nic ? joinDot([x.nic.name, x.nicSpeed, x.nic.nic_model, x.nic.driver]) : "");
  const ct = $derived(`${t("k.conntrack")} ${I.num(x.ct.count)} / ${I.num(x.ct.max)}`);
  const devMeta = $derived(joinDot([t("ndisks", { n: st.devices.length }), smart || smartOn ? "SMART" : ""]));
  const nm = $derived(t("nmounts", { n: x.fs.filter(f => f.network).length }));
  const gpuRows = $derived(!g ? [] : [
    [t("g.usage"), g.util, I.pct(g.util), null],
    g.vram_total ? [t("g.vram"), pctOf(g.vram_used, g.vram_total), I.size(g.vram_used), I.size(g.vram_total)] : null,
    g.temp != null ? [t("g.temp"), pctOf(g.temp - 20, 70), `${Math.round(g.temp)} °C`, null] : null,
    g.power_w != null ? [t("g.power"), g.power_cap_w ? pctOf(g.power_w, g.power_cap_w) : 0, `${I.num(g.power_w, 1)} W`, g.power_cap_w ? `${g.power_cap_w} W` : null] : null,
  ].filter(Boolean));
  const figs = $derived([
    [t("k.retrans"), I.pct(th.retrans_rate_1m, 2), t("sinceboot", { v: I.pct(th.retrans_rate_boot, 2) }), th.retrans_rate_1m > 2],
    [t("f.estab"), I.num(th.curr_estab), t("nlisten", { n: net.tcp.listen }), false],
    [t("k.inbound"), I.num(th.passive_opens_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.passive_opens) }), false],
    [t("k.outbound"), I.num(th.active_opens_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.active_opens) }), false],
    [t("f.failed"), I.num(th.attempt_fails_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.attempt_fails) }), false],
    [t("k.resets"), I.num(th.resets_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.estab_resets + th.totals.out_rsts) }), false],
    [t("k.drops"), I.num(th.listen_drops_rate, 1) + "/s", t("timeouts", { v: I.num(th.timeouts_rate, 1) + "/s" }), th.listen_drops_rate > 0],
    [t("k.udperr"), I.num(net.udp_health.in_errs_rate, 1) + "/s", t("ntotal", { n: net.udp_health.in_errs_total || 0 }), false],
  ]);
</script>

{#snippet face(label, vals, a, b, cls, num, unit)}
  <div class="vital {cls}"><Hist {vals} /><span class="lb">{label}</span><span class="nm">{num}<em>{unit}</em></span><span class="sb"><b>{a}</b><br /><span class:wt={cls === "bad"}>{b}</span></span></div>
{/snippet}

{#snippet rearFace(label, headline, cells, more)}
  <div class="vital back" class:mx={more}><span class="lb">{label}</span><span class="bd"><span class="hl">{headline}</span><span class="cells">{#each cells as [k, v]}<span><b>{v}</b><i>{k}</i></span>{/each}</span></span>{#if more}<button type="button" class="xp" aria-label={t("more.open")} data-more={more} onclick={() => onmore(more)}><Icon name="expand" size={13} sw={2} /></button>{/if}</div>
{/snippet}

{#snippet card(k, title, meta, cls, body, isBack, more, chip)}
  <section class="card" class:back={isBack} data-card={isBack ? null : k}><div class="card-h"><span class="ix">{ix(k)}</span><h3>{title}</h3><span class="m {cls}">{meta}{#if chip}{meta ? " · " : ""}<span class="tag xs">{chip}</span>{/if}</span>{#if more}<button type="button" class="xp" aria-label={t("more.open")} data-more={more} onclick={() => onmore(more)}><Icon name="expand" size={13} sw={2} /></button>{/if}</div>{@render body()}</section>
{/snippet}

<Flip id="cpu" delay={20}>
  {#snippet front()}{@render face(t("v.cpu"), x.hist.cpu, t("load", { v: c.load.map(v => I.num(v || 0, 1)).join(" ") }), t("cores", { n: x.h.cores }), x.status === "ok" ? "" : x.status, I.num(c.total.pct, 1), "%")}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.cpu"), joinDot([x.cpuModel, `${x.h.cores}C/${x.h.threads}T`, x.ghz, x.cpuW != null ? `${I.num(x.cpuW, 1)} W` : ""]), [[t("k.user"), I.pct(c.total.user)], [t("k.system"), I.pct(c.total.system)], [t("k.iowait"), I.pct(c.total.iowait, 1)], [t("k.steal"), I.pct(c.total.steal, 1)]], "cpu")}{/snippet}
</Flip>
<Flip id="mem" delay={45}>
  {#snippet front()}{@render face(t("v.mem"), x.hist.mem, I.size(m.used), t("avail", { v: I.size(m.available_incl_arc) }), "", I.num(x.memP), "%")}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.mem"), t("b.mem", { v: I.size(m.total), s: I.size(m.swap_total) }), [m.arc ? [t("k.arc"), I.size(m.arc.size)] : [t("k.used"), I.size(m.used)], [t("k.free"), I.size(m.available)], [t("k.cache"), I.size(m.cache)], [t("k.swap"), I.size(m.swap_used)]], "mem")}{/snippet}
</Flip>
<Flip id="net" delay={70}>
  {#snippet front()}{@render face(t("v.net"), x.hist.rx, "↑ " + I.size(net.tx_bps, true), t("conn", { n: I.num(th.curr_estab) }), "", rx.n, rx.u)}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.net"), nicHead || t("ifaces", { n: x.ifaces.length }), vn ? [[t("k.rxboot"), I.size(net.rx_total)], [t("k.txboot"), I.size(net.tx_total)], [`${t("thismonth")} ↓`, I.size(vn.this_month_rx)], [`${t("thismonth")} ↑`, I.size(vn.this_month_tx)]] : [[t("k.rxboot"), I.size(net.rx_total)], [t("k.txboot"), I.size(net.tx_total)], [t("k.retrans"), I.pct(th.retrans_rate_1m, 2)], [t("k.conntrack"), I.pct(pctOf(x.ct.count, x.ct.max))]])}{/snippet}
</Flip>
<Flip id="dsk" delay={95}>
  {#snippet front()}{@render face(t("v.dsk"), x.hist.dsk, t("freeof", { v: I.size(st.summary.free), t: I.size(st.summary.total) }), x.poolBad ? t("degraded", { name: x.poolBad.name }) : t("healthy"), x.poolBad ? "bad" : "", I.num(x.stoP), "%")}{/snippet}
  {#snippet rear()}{@render rearFace(t("v.dsk"), x.models || t("ndisks", { n: st.summary.disks }), [[t("k.read"), I.size(x.ioR, true)], [t("k.write"), I.size(x.ioW, true)], [t("k.disks"), st.summary.disks], [t("k.mounts"), st.summary.network_mounts]])}{/snippet}
</Flip>

{#snippet hdr(a, b)}<div class="lrow hdr"><span class="n"></span><span class="v">{a}</span><span class="v2">{b}</span></div>{/snippet}
{#snippet kv(k, v, cls, sub)}<div class="lrow kv"><span class="n">{k}</span><span class="v {cls || ''}">{v}{#if sub}<small>{sub}</small>{/if}</span></div>{/snippet}

{#snippet tempsBody()}{#each x.hottest.slice(0, 4) as s}<Lrow n={s.short} sub={s.chip || ""} p={pctOf(s.c - 20, s.limit - 20)} v={I.num(s.c, 1) + " °C"} v2={Math.round(s.limit) + "°"} cls={s.status} />{/each}{/snippet}
{#snippet fansBody()}{#each x.fans as f}<Lrow n={f.name} sub={f.where} v={I.num(f.rpm)} v2={t("rpm")} />{/each}{#if x.hiddenTemps}<div class="lrow note">{t("hidden", { n: x.hiddenTemps })}</div>{/if}{/snippet}
{#snippet gpuBody()}
  {#each gpuRows as [k, v, a, b]}<Lrow n={k} p={v} v={a} v2={b} />{/each}
  {#each g.procs || [] as p}<Lrow n={p.name} sub={String(p.pid)} v={I.size(p.vram)} />{/each}
  {#if g.clock_mhz != null || g.fan_pct != null}<div class="lrow note">{joinDot([g.clock_mhz != null && `${t("g.clock")} ${g.clock_mhz} MHz`, g.fan_pct != null && `${t("g.fan")} ${I.pct(g.fan_pct)}`])}</div>{/if}
{/snippet}
{#snippet procBody()}{@render hdr(t("c.cpu"), t("c.mem"))}{#each x.top.slice(0, 5) as p}<Lrow n={p.comm} sub={p.user} v={I.num(p.cpu)} v2={I.size(p.rss)} />{/each}<div class="lrow note">{t("p.summary", { p: I.num(x.procs.count), t: I.num(x.procs.threads), z: x.procs.zombies })}</div>{/snippet}
{#snippet memBody()}{@render hdr(t("c.mem"), "%")}{#each x.byMem.slice(0, 5) as p}<Lrow n={p.comm} sub={p.user} v={I.size(p.rss)} v2={I.num(p.mem, 1)} />{/each}{/snippet}
{#snippet netBody()}
  {@render hdr(t("c.in"), t("c.out"))}
  {#each x.ifsTop as f}<Lrow n={f.name} sub={f.addrs[0] ? `${f.addrs[0].addr}/${f.addrs[0].prefix}` : ""} v={I.size(f.rx_bps)} v2={I.size(f.tx_bps)} dot={f.state === "up" ? "ok" : "idle"} />{/each}
  {#each x.groups as gp}<Lrow n={gp.label} sub={String(gp.items.length)} v={I.size(sum(gp.items, "rx_bps"))} v2={I.size(sum(gp.items, "tx_bps"))} />{/each}
{/snippet}
{#snippet linkBody()}
  {@render hdr(t("c.link"), t("c.total"))}
  {#each x.ifsTop as f}<Lrow n={f.name} sub={`${t("cls." + f.cls)}${f.vm_id ? " " + f.vm_id : ""}`} v={f.speed ? x.speedText(f.speed) : f.docker_network || "—"} v2={I.size(f.rx_total + f.tx_total)} />{/each}
  {#each x.groups as gp}<Lrow n={gp.label} sub={String(gp.items.length)} v="" v2={I.size(sum(gp.items, "rx_total") + sum(gp.items, "tx_total"))} />{/each}
{/snippet}
{#snippet figBody(a)}<div class="figs4 tf">{#each a as [label, val, sub, warn]}<div><b class:wt={warn}>{val}</b><i>{label}</i><span>{sub}</span></div>{/each}</div>{/snippet}
{#snippet tcpRear()}{@render figBody(figs.slice(4))}{/snippet}
{#snippet tcpFront()}
  {@render figBody(figs.slice(0, 4))}
  <div class="lrow note">{joinDot([`time_wait ${net.tcp.time_wait}`, `syn_recv ${net.tcp.syn_recv}`, `fin_wait ${(net.tcp.fin_wait1 || 0) + (net.tcp.fin_wait2 || 0)}`, `close_wait ${net.tcp.close_wait}`])}</div>
{/snippet}
{#snippet svcBody()}
  {#if x.sv.top.length}{@render hdr(t("c.cpu"), t("c.mem"))}{/if}
  {#each svcRows as u}
    {#if u.bad}<Lrow n={u.unit} v={u.sub || ""} cls="down" dot="down" />{:else}<Lrow n={u.unit} v={I.num(u.cpu_pct, 1)} v2={I.size(u.mem_bytes)} dot="ok" />{/if}
  {/each}
{/snippet}
{#snippet poolBody()}
  {#each x.pools as p}
    <Lrow n={p.name} p={p.cap} v={I.size(p.usable_used + p.usable_avail)} v2={stText(p.health)} dot={p.health === "ONLINE" ? "ok" : "warn"} cls={p.health === "ONLINE" ? "" : "warn"} />
    <div class="lrow note"><span>{joinDot([p.scanText, `${t("k.frag")} ${I.pct(p.frag)}`, `${I.num(p.compressratio, 2)}×`])}{#if p.errors}<span class="wt"> · {t("errors", { n: p.errors })}</span>{/if}</span></div>
    {#each p.vdevs as v}<Lrow n={v.name} sub={v.kind} v="" v2={stText(v.state)} cls={v.state === "ONLINE" ? "ind" : "ind warn"} />{/each}
  {/each}
{/snippet}
{#snippet poolRear()}
  {@render hdr(t("c.temp"), t("c.errors"))}
  {#each x.pools as p}{#each p.vdevs as v}{#each v.children as k}<Lrow n={k.name} sub={joinDot([k.model, k.size ? I.size(k.size) : "", k.state === "ONLINE" ? "" : stText(k.state)])} v={deg(k.temp)} v2={k.errs ? `${k.read_errors}/${k.write_errors}/${k.cksum_errors}` : "—"} cls={k.errs || k.state !== "ONLINE" ? "warn" : ""} />{/each}{/each}{/each}
{/snippet}
{#snippet dsBody()}
  {@render hdr(t("c.used"), t("c.ratio"))}
  {#each x.datasets.slice(0, 5) as v}
    <div class="lrow"><span class="n">{v.name}{#if v.encryption && v.encryption !== "off"}<span class="lk"><Icon name="lock" size={11} sw={2} /></span>{/if}<i>{v.mountpoint}</i></span><Segm v={pctOf(v.used, x.maxDs)} /><span class="v">{I.size(v.used)}</span><span class="v2">{I.num(v.compressratio || 1, 2)}×</span></div>
  {/each}
{/snippet}
{#snippet dsRear()}{@render hdr(t("c.snap"), t("c.comp"))}{#each x.datasets.slice(0, 5) as v}<Lrow n={v.name} v={I.size(v.used_by_snapshots || 0)} v2={v.compression} />{/each}{/snippet}
{#snippet devBody()}{@render hdr(t("c.temp"), t("c.size"))}{#each st.devices.slice(0, 5) as v}<Lrow n={v.name} sub={joinDot([x.sleepNote(v.smart), v.smart && v.smart.wear != null ? `${t("c.wear")} ${I.pct(v.smart.wear)}` : "", v.model || ""])} v={deg(v.temp, " °C")} v2={I.size(v.size)} dot={v.smart ? (v.smart.asleep || v.smart.unchecked ? "idle" : v.smart.passed === false ? "down" : "ok") : ""} cls={v.smart && v.smart.passed === false ? "down" : ""} />{/each}{#each x.vols.slice(0, 3) as p (p.id)}<Lrow n={p.name} sub={p.kind} p={p.cap} v={I.pct(p.cap)} dot={p.bad ? "warn" : "ok"} cls={p.cap > 80 || p.bad ? "warn" : ""} />{/each}{/snippet}
{#snippet devRear()}{@render hdr(t("c.read"), t("c.write"))}{#each st.devices.slice(0, 5) as v}<Lrow n={v.name} sub={`${I.pct(v.busy)} · ${I.num(v.read_iops + v.write_iops)} IOPS`} p={v.busy} v={I.size(v.read_bps, true)} v2={I.size(v.write_bps, true)} cls={v.busy > 90 ? "warn" : ""} />{/each}{/snippet}
{#snippet fsBody()}{@render hdr(t("c.used"), t("c.free"))}{#each x.fs.slice(0, 5) as f}<Lrow n={f.mount} sub={f.fs_type} p={f.pct} v={I.size(f.used)} v2={I.size(f.free)} cls={f.pct > 85 ? "warn" : ""} />{/each}{/snippet}
{#snippet fsRear()}{@render hdr("%", t("c.inodes"))}{#each x.fs.slice(0, 5) as f}<Lrow n={f.mount} sub={f.source} v={I.pct(f.pct)} v2={I.pct(f.inodes)} />{/each}{/snippet}
{#snippet ctnBody()}
  {#if docker}
    {#if docker.cmd}<p class="note"><code class="cmd">{docker.cmd}</code></p>{/if}
  {:else}
    {#each x.ctn.slice(0, 5) as k}<Lrow n={k.name} sub={k.image} v={k.state} dot={k.state === "running" ? "ok" : "idle"} />{/each}
  {/if}
{/snippet}
{#snippet kubeBody()}
  {#if ks}
    <div class="figs4">{#each [[t("k8.nodes"), `${ks.nodesReady}/${ks.nodes}`], [t("k8.pods"), `${ks.running}/${ks.pods}`], [t("k8.problems"), ks.bad.length], [t("c.restarts"), I.num(ks.restarts)]] as [k, v]}<div><b>{v}</b><i>{k}</i></div>{/each}</div>
    {#each ks.bad.slice(0, 4) as p}<Lrow n={p.name} sub={p.ns} v={p.status} dot={p.level} cls={p.level} />{/each}
    {#if !ks.bad.length}<div class="lrow note">{t("k8.ok")}</div>{/if}
  {:else if kube && kube.error}
    <div class="lrow note">{kube.error === "absent" ? t("k8.absent") : kube.error}</div>
  {/if}
{/snippet}
{#snippet sysBody()}
  {@render kv(t("y.kernel"), `${x.h.kernel} ${x.h.arch}`)}
  {@render kv(t("y.booted"), t("y.ago", { v: I.dur(sy.uptime) }))}
  {@render kv(t("y.sync"), sy.time_synced ? t("y.synced") : t("y.unsynced"), sy.time_synced ? "" : "wt")}
  {@render kv(t("y.reboot"), sy.reboot_required ? t("y.reboot.req") : t("y.noreboot"), sy.reboot_required ? "wt" : "")}
  {#if x.user}{@render kv(t("y.signed"), joinDot([`${x.user.user}@${x.user.tty}`, x.user.from, x.user.since]))}{/if}
  {@render kv(t("y.files"), `${I.num(sy.files_used)} / ${I.num(sy.files_max)}`)}
  {#if x.latency != null && x.hop != null}{@render kv(t("y.latency"), `${x.latency} ms`, "", t("y.relay", { a: x.latency - x.hop, b: x.hop }))}{/if}
  {#if x.fingerprint}{@render kv(t("y.ssh"), `${x.fingerprint.slice(0, 22)}…`)}{/if}
{/snippet}
{#snippet accBody()}{#each [...x.locked, ...x.rooted] as a (a.id)}<div class="lrow kv" data-cap={a.id} data-state={a.state}><span class="n">{a.label}{#if a.note}<i>{a.note}</i>{/if}</span><span class="v"><span class="tag xs" class:accent={a.state === "available"}>{a.state === "available" ? a.via : a.text}</span></span></div>{/each}{/snippet}

{#if have.sen}
  {#if x.fans.length}
    <Flip id="temps" delay={dl("sen")}>
      {#snippet front()}{@render card("sen", t("s.temps"), joinDot([x.hot.short, t("below", { n: Math.round(x.hot.gap) })]), x.hot.status, tempsBody, false, "sen")}{/snippet}
      {#snippet rear()}{@render card("sen", t("s.fans"), "", "", fansBody, true, "sen")}{/snippet}
    </Flip>
  {:else}
    <div in:rise={{ delay: dl("sen") }}>{@render card("sen", t("s.temps"), joinDot([x.hot.short, t("below", { n: Math.round(x.hot.gap) })]), x.hot.status, tempsBody, false, "sen")}</div>
  {/if}
{/if}
{#if have.gpu}
  <div in:rise={{ delay: dl("gpu") }} id="mgpu">{@render card("gpu", t("s.gpu"), g.model.replace(/^NVIDIA | Generation$/g, ""), "", gpuBody, false)}</div>
{/if}
{#if have.proc}
  <Flip id="procs" delay={dl("proc")}>
    {#snippet front()}{@render card("proc", t("s.procs"), t("running", { n: I.num(x.procs.count) }), "", procBody, false, "proc")}{/snippet}
    {#snippet rear()}{@render card("proc", t("s.bymem"), t("threads", { n: I.num(x.procs.threads) }), "", memBody, true, "proc")}{/snippet}
  </Flip>
{/if}
<Flip id="net2" delay={dl("ifs")}>
  {#snippet front()}{@render card("ifs", t("s.ifaces"), t("ifaces", { n: x.ifaces.length }), "", netBody, false, "ifs")}{/snippet}
  {#snippet rear()}{@render card("ifs", t("s.ifaces"), x.ifCounts, "", linkBody, true, "ifs")}{/snippet}
</Flip>
<Flip id="tcp" delay={dl("tcp")}>
  {#snippet front()}{@render card("tcp", t("s.tcp"), ct, "", tcpFront, false)}{/snippet}
  {#snippet rear()}{@render card("tcp", t("s.tcp"), ct, "", tcpRear, true)}{/snippet}
</Flip>
{#if have.svc}
  <div in:rise={{ delay: dl("svc") }} id="msvc">{@render card("svc", t("s.svc"), x.sv.failed.length ? t("nfailed", { n: x.sv.failed.length }) : t("allrun"), x.sv.failed.length ? "down" : "", svcBody, false, "svc")}</div>
{/if}
{#if have.pool}
  <Flip id="pool" delay={dl("pool")}>
    {#snippet front()}{@render card("pool", t("s.pools"), x.zfsVersion ? `OpenZFS ${x.zfsVersion}` : "", "", poolBody, false)}{/snippet}
    {#snippet rear()}{@render card("pool", t("s.disks"), x.zfsVersion ? `OpenZFS ${x.zfsVersion}` : "", "", poolRear, true)}{/snippet}
  </Flip>
{/if}
{#if have.ds}
  <Flip id="ds" delay={dl("ds")}>
    {#snippet front()}{@render card("ds", t("s.ds"), t("nds", { n: x.datasetCount }), "", dsBody, false, "ds")}{/snippet}
    {#snippet rear()}{@render card("ds", t("s.ds"), t("nds", { n: x.datasetCount }), "", dsRear, true, "ds")}{/snippet}
  </Flip>
{/if}
{#if st.devices.length}
  <Flip id="sto" delay={dl("dev")}>
    {#snippet front()}{@render card("dev", t("s.disks"), devMeta, "", devBody, false, st.devices.length > 5 ? "fs" : null, smart ? smart.text : "")}{/snippet}
    {#snippet rear()}{@render card("dev", t("s.disks"), devMeta, "", devRear, true, st.devices.length > 5 ? "fs" : null, smart ? smart.text : "")}{/snippet}
  </Flip>
{:else}
  <div in:rise={{ delay: dl("dev") }}>{@render card("dev", t("s.disks"), smart || smartOn ? "SMART" : "", "", devBody, false, null, smart ? smart.text : "")}</div>
{/if}
<Flip id="fs" delay={dl("fs")}>
  {#snippet front()}{@render card("fs", t("s.fs"), nm, "", fsBody, false, "fs")}{/snippet}
  {#snippet rear()}{@render card("fs", t("s.fs"), nm, "", fsRear, true, "fs")}{/snippet}
</Flip>
{#if have.ctn}
  <div in:rise={{ delay: dl("ctn") }} id="mctn">{@render card("ctn", t("s.ctn"), docker ? "" : `${x.ctnUp} / ${x.ctn.length}`, "", ctnBody, false, docker ? null : "ctn", docker ? docker.text : "")}</div>
{/if}
{#if have.k8s}
  <div in:rise={{ delay: dl("k8s") }} id="mk8s">{@render card("k8s", t("s.k8s"), ks ? t("k8.ready", { a: ks.nodesReady, b: ks.nodes }) : "", ks && ks.nodesReady < ks.nodes ? "warn" : "", kubeBody, false, "k8s")}</div>
{/if}
<div in:rise={{ delay: dl("sys") }} id="msys">{@render card("sys", t("s.sys"), x.h.virt === "bare-metal" ? t("y.bare") : x.h.virt, "", sysBody, false)}</div>
<div in:rise={{ delay: dl("acc") }} id="macc">{@render card("acc", t("s.acc"), t("acc.n", { a: x.caps.filter(a => a.state === "available").length, b: x.caps.length }), "", accBody, false)}</div>

<style>
  .wt { color: var(--warn); }
  .vital.back.mx { grid-template-columns: auto minmax(0, 1fr) auto; }
  .vital.back .xp { width: 30px; height: 30px; margin: 0 -4px 0 0; }
  .card-h h3 { flex: none; max-width: 62%; overflow: hidden; text-overflow: ellipsis; }
  .tf { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  .tf > div { min-width: 0; }
  .tf b { font-size: 20px; }
  .tf b.wt, .note .wt { color: var(--warn); }
  .tf i { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .tf span { display: block; font-size: 11px; color: var(--ink-3); overflow-wrap: anywhere; margin-top: 1px; }
  .kv .n { flex: none; max-width: 45%; color: var(--ink-2); white-space: normal; }
  .kv .v { flex: 1; width: auto; min-width: 0; white-space: normal; overflow-wrap: anywhere; padding: 4px 0; }
  .kv .v small { display: block; font-size: 11px; font-weight: 400; color: var(--ink-3); }
  .kv .tag { white-space: normal; height: auto; min-height: 19px; text-align: left; }
  .kv .n i { display: block; margin: 2px 0 0; }
  .lk { color: var(--ink-3); margin-left: 6px; }
  :global(#mgrid .lrow.ind .n) { padding-left: 14px; }
  .note { margin: 0; }
  .cmd { display: block; white-space: pre-wrap; overflow-wrap: anywhere; font-size: 12px; }
</style>
