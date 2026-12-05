<script>
  import Cell from "./Cell.svelte";
  import Segm from "./Segm.svelte";
  import Kv from "./Kv.svelte";
  import Lrow from "./Lrow.svelte";
  import Icon from "./Icon.svelte";
  import { app } from "../lib/store.svelte.js";
  import { t, fmt } from "../lib/i18n.svelte.js";
  import { deg, joinDot } from "../lib/adapt.js";
  import { pctOf } from "../lib/util.js";
  import { kubeSummary } from "../lib/view.svelte.js";

  let { x, lay, kube, onmore } = $props();
  const I = $derived(fmt());
  const net = $derived(x.net);
  const th = $derived(x.th);
  const sy = $derived(x.sy);
  const sum = (a, k) => a.reduce((s, v) => s + v[k], 0);
  const stText = v => (v === "ONLINE" ? t("st.online") : v === "DEGRADED" ? t("st.degraded") : String(v).toLowerCase());
  const smart = $derived(x.cap("storage.smart"));
  const smartOn = $derived(x.st.devices.some(v => v.smart));
  const docker = $derived(x.cap("containers.docker"));
  const ks = $derived(kubeSummary(kube));
  const figs = $derived([
    [t("k.retrans"), I.pct(th.retrans_rate_1m, 2), t("sinceboot", { v: I.pct(th.retrans_rate_boot, 2) }), th.retrans_rate_1m> 2],
    [t("k.inbound"), I.num(th.passive_opens_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.passive_opens) }), false],
    [t("k.outbound"), I.num(th.active_opens_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.active_opens) }), false],
    [t("f.estab"), I.num(th.curr_estab), t("nlisten", { n: net.tcp.listen }), false],
    [t("f.failed"), I.num(th.attempt_fails_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.attempt_fails) }), false],
    [t("k.resets"), I.num(th.resets_rate, 1) + "/s", t("ntotal", { n: I.num(th.totals.estab_resets + th.totals.out_rsts) }), false],
    [t("k.drops"), I.num(th.listen_drops_rate, 1) + "/s", t("timeouts", { v: I.num(th.timeouts_rate, 1) + "/s" }), th.listen_drops_rate> 0],
    [t("k.udperr"), I.num(net.udp_health.in_errs_rate, 1) + "/s", t("ntotal", { n: net.udp_health.in_errs_total || 0 }), false],
  ]);
</script>

{#snippet ifRow(f, sub)}
  <tr class:sub hidden={sub && !app.open[f.cls]}>
    <td><i class="dot {f.state === 'up' ? 'ok' : 'idle'}"></i>{f.name}</td>
    <td class="dim">{t("cls." + f.cls)}{f.vm_id ? " " + f.vm_id : ""}</td>
    <td>{#if f.addrs[0]}{f.addrs[0].addr}/{f.addrs[0].prefix}{:else}<span class="dim">{f.master ? "→ " + f.master : "—"}</span>{/if}</td>
    <td class="dim">{f.speed ? x.speedText(f.speed) : f.docker_network || ""}</td>
    <td class="r">{I.size(f.rx_bps, true)}</td><td class="r">{I.size(f.tx_bps, true)}</td><td class="r dim">{I.size(f.rx_total + f.tx_total)}</td>
  </tr>
{/snippet}

<Cell id="ifs" span={lay.span.ifs} n={lay.ix.ifs} title={t("s.ifaces")} meta={x.ifCounts} onmore={() => onmore("ifs")}>
  <table class="dt">
    <thead><tr><th>{t("c.name")}</th><th class="w-cls">{t("c.type")}</th><th class="w-ip">{t("c.addr")}</th><th class="w-s">{t("c.link")}</th><th class="w-dev r">{t("c.in")}</th><th class="w-dev r">{t("c.out")}</th><th class="w-dev r">{t("c.total")}</th></tr></thead>
    <tbody>
      {#each x.shown as f}{@render ifRow(f, false)}{/each}
      {#each x.groups as gp}
        <tr class="grp" class:open={app.open[gp.k]} data-t={gp.k} onclick={() => (app.open[gp.k] = !app.open[gp.k])}>
          <td colspan="2"><span class="chev" class:turn={app.open[gp.k]}><Icon name="chevron" size={11} sw={2} /></span> {gp.label} <span class="dim" style="font-weight:400">{gp.items.length}</span></td><td></td><td></td>
          <td class="r">{I.size(sum(gp.items, "rx_bps"), true)}</td><td class="r">{I.size(sum(gp.items, "tx_bps"), true)}</td><td class="r dim">{I.size(sum(gp.items, "rx_total") + sum(gp.items, "tx_total"))}</td>
        </tr>
        {#each gp.items as f}{@render ifRow(f, true)}{/each}
      {/each}
    </tbody>
  </table>
</Cell>

<Cell id="tcp" span={lay.span.tcp} n={lay.ix.tcp} title={t("s.tcp")} meta={`${t("k.conntrack")} ${I.num(x.ct.count)} / ${I.num(x.ct.max)}`}>
  <div class="dfigs">{#each figs as [label, val, sub, warn]}<div><small>{label}</small><b class:warn>{val}</b><span>{sub}</span></div>{/each}</div>
  <div class="foot"><Kv pairs={[["time_wait", net.tcp.time_wait], ["syn_recv", net.tcp.syn_recv], ["fin_wait", (net.tcp.fin_wait1 || 0) + (net.tcp.fin_wait2 || 0)], ["close_wait", net.tcp.close_wait]]} /></div>
</Cell>

{#if lay.have.svc}
  <Cell id="svc" span={lay.span.svc} n={lay.ix.svc} title={t("s.svc")} meta={x.sv.failed.length ? t("nfailed", { n: x.sv.failed.length }) : t("allrun")} metaCls={x.sv.failed.length ? "down" : ""} onmore={() => onmore("svc")}>
    <table class="dt">
      <thead><tr><th>{t("c.unit")}</th><th class="w-n r">{t("c.cpu")}</th><th class="w-nn r">{t("c.mem")}</th><th class="w-st r">{t("c.tasks")}</th></tr></thead>
      <tbody>
        {#each x.sv.failed as u}<tr><td><i class="dot down"></i>{u.unit}</td><td colspan="3" class="r" style="color:var(--down)">{u.sub || ""}</td></tr>{/each}
        {#each x.sv.top.slice(0, 5) as u}<tr><td><i class="dot ok"></i>{u.unit}</td><td class="r">{I.num(u.cpu_pct, 1)}</td><td class="r">{I.size(u.mem_bytes)}</td><td class="r dim">{u.tasks != null ? u.tasks : "—"}</td></tr>{/each}
      </tbody>
    </table>
  </Cell>
{/if}

{#if lay.have.pool}
  <Cell id="pool" span={lay.span.pool} n={lay.ix.pool} title={t("s.pools")} meta={x.zfsVersion ? `OpenZFS ${x.zfsVersion}` : ""}>
    <table class="dt">
      <thead><tr><th>{t("c.pooldev")}</th><th class="w-mod">{t("c.model")}</th><th class="w-bar"></th><th class="w-dev r">{t("c.size")}</th><th class="w-st r">{t("c.temp")}</th><th class="w-err r">{t("c.errors")}</th><th class="w-dev r">{t("c.state")}</th></tr></thead>
      <tbody>
        {#each x.pools as p}
          <tr>
            <td style="font-weight:600" colspan="2"><i class="dot {p.health === 'ONLINE' ? 'ok' : 'warn'}"></i>{p.name}<span class="dim" style="font-weight:400;margin-left:8px">{joinDot([p.scanText, `${t("k.frag")} ${I.pct(p.frag)}`, `${I.num(p.compressratio, 2)}×`])}</span></td>
            <td><Segm v={p.cap} cls={p.cap> 80 ? "warn" : ""} /></td><td class="r">{I.size(p.usable_used + p.usable_avail)}</td><td></td>
            <td class="r" class:dim={!p.errors} class:bad={p.errors}>{p.errors || "—"}</td><td class="r" class:bad={p.health !== "ONLINE"}>{stText(p.health)}</td>
          </tr>
          {#each p.vdevs as v}
            <tr class="sub"><td style="padding-left:14px">{v.name}</td><td class="dim">{v.kind}</td><td></td><td></td><td></td><td></td><td class="r dim">{stText(v.state)}</td></tr>
            {#each v.children as k}
              <tr class="sub"><td style="padding-left:28px">{k.name}</td><td class="dim">{k.model || ""}</td><td></td><td class="r">{k.size ? I.size(k.size) : ""}</td><td class="r">{deg(k.temp)}</td>
                <td class="r" class:dim={!k.errs} class:bad={k.errs}>{k.errs ? `${k.read_errors}/${k.write_errors}/${k.cksum_errors}` : "—"}</td><td class="r" class:dim={k.state === "ONLINE"} class:bad={k.state !== "ONLINE"}>{stText(k.state)}</td></tr>
            {/each}
          {/each}
        {/each}
      </tbody>
    </table>
  </Cell>
{/if}

{#if lay.have.ds}
  <Cell id="ds" span={lay.span.ds} n={lay.ix.ds} title={t("s.ds")} meta={t("nds", { n: x.datasetCount })} onmore={() => onmore("ds")}>
    <table class="dt">
      <thead><tr><th>{t("c.name")}</th><th class="w-bar"></th><th class="w-dev r">{t("c.used")}</th><th class="w-dev r">{t("c.snap")}</th><th class="w-s r">{t("c.ratio")}</th><th class="w-s">{t("c.comp")}</th><th class="w-mod">{t("c.mount")}</th></tr></thead>
      <tbody>
        {#each x.datasets as v}
          <tr><td>{v.name}{#if v.encryption && v.encryption !== "off"} <span class="dim"><Icon name="lock" size={11} sw={2} /></span>{/if}</td><td><Segm v={pctOf(v.used, x.maxDs)} /></td><td class="r">{I.size(v.used)}</td><td class="r dim">{I.size(v.used_by_snapshots || 0)}</td><td class="r">{I.num(v.compressratio || 1, 2)}×</td><td class="dim">{v.compression}</td><td class="dim">{v.mountpoint}</td></tr>
        {/each}
      </tbody>
    </table>
  </Cell>
{/if}

<Cell id="dev" span={lay.span.dev} n={lay.ix.dev} title={t("s.disks")} meta={smart || smartOn ? "SMART" : ""} tag={smart ? smart.text : ""}>
  <table class="dt">
    <thead><tr><th class="w-s">{t("c.device")}</th><th>{t("c.model")}</th><th class="w-s r">{t("c.size")}</th><th class="w-st r">{t("c.temp")}</th>{#if smartOn}<th class="w-st r">{t("c.wear")}</th>{/if}<th class="w-bar">{t("c.busy")}</th><th class="w-st r"></th><th class="w-dev r">{t("c.read")}</th><th class="w-dev r">{t("c.write")}</th><th class="w-n r">IOPS</th></tr></thead>
    <tbody>
      {#each x.st.devices as v}
        <tr data-dev={v.name} data-smart={v.smart ? (v.smart.asleep ? "asleep" : v.smart.unchecked ? "nocheck" : v.smart.passed === false ? "bad" : "ok") : null}><td>{v.name}</td><td class="dim an">{#if v.smart}<i class="dot {v.smart.asleep || v.smart.unchecked ? 'idle' : v.smart.passed === false ? 'down' : 'ok'}"></i>{/if}{v.model || ""}{#if v.smart && (v.smart.asleep || v.smart.unchecked)}<i class="sl">{x.sleepNote(v.smart)}</i>{/if}</td><td class="r">{I.size(v.size)}</td><td class="r">{deg(v.temp)}</td>{#if smartOn}<td class="r" class:bad={v.smart && v.smart.wear >= 90}>{v.smart && v.smart.wear != null ? I.pct(v.smart.wear) : "—"}</td>{/if}<td><Segm v={v.busy} cls={v.busy> 90 ? "warn" : ""} /></td><td class="r dim">{I.pct(v.busy)}</td><td class="r">{I.size(v.read_bps, true)}</td><td class="r">{I.size(v.write_bps, true)}</td><td class="r dim">{I.num(v.read_iops + v.write_iops)}</td></tr>
      {/each}
    </tbody>
  </table>
</Cell>

<Cell id="fs" span={lay.span.fs} n={lay.ix.fs} title={t("s.fs")} meta={t("nmounts", { n: x.fs.filter(f => f.network).length })} onmore={() => onmore("fs")}>
  <table class="dt">
    <thead><tr><th>{t("c.mount")}</th><th class="w-st">{t("c.type")}</th><th>{t("c.source")}</th><th class="w-bar"></th><th class="w-st r"></th><th class="w-dev r">{t("c.used")}</th><th class="w-dev r">{t("c.free")}</th><th class="w-n r">{t("c.inodes")}</th></tr></thead>
    <tbody>
      {#each x.fs.slice(0, 14) as f}
        <tr><td>{f.mount}</td><td class="dim">{f.fs_type}</td><td class="dim">{f.source}</td><td><Segm v={f.pct} cls={f.pct> 85 ? "warn" : f.network ? "neutral" : ""} /></td><td class="r dim">{I.pct(f.pct)}</td><td class="r">{I.size(f.used)}</td><td class="r">{I.size(f.free)}</td><td class="r dim">{I.pct(f.inodes)}</td></tr>
      {/each}
    </tbody>
  </table>
</Cell>

{#if lay.have.ctn}
  <Cell id="ctn" span={lay.span.ctn} n={lay.ix.ctn} title={t("s.ctn")} meta={docker ? "" : `${x.ctnUp} / ${x.ctn.length}`} tag={docker ? docker.text : ""} onmore={docker ? null : () => onmore("ctn")}>
    {#if docker}
      {#if docker.cmd}<p class="note"><code style="margin-top:0">{docker.cmd}</code></p>{/if}
    {:else}
      {#each x.ctn.slice(0, 7) as k}<Lrow n={k.name} sub={k.image} v={k.state} dot={k.state === "running" ? "ok" : "idle"} />{/each}
    {/if}
  </Cell>
{/if}

{#if lay.have.k8s}
  <Cell id="k8s" span={lay.span.k8s} n={lay.ix.k8s} title={t("s.k8s")} meta={ks ? t("k8.ready", { a: ks.nodesReady, b: ks.nodes }) : ""} metaCls={ks && ks.nodesReady < ks.nodes ? "warn" : ""} onmore={() => onmore("k8s")}>
    {#if ks}
      <div class="dfigs kf">{#each [[t("k8.nodes"), `${ks.nodesReady}/${ks.nodes}`, ks.nodesReady < ks.nodes], [t("k8.pods"), `${ks.running}/${ks.pods}`, false], [t("k8.problems"), ks.bad.length, ks.bad.length > 0], [t("c.restarts"), I.num(ks.restarts), false]] as [label, val, warn]}<div><small>{label}</small><b class:warn>{val}</b></div>{/each}</div>
      {#each ks.bad.slice(0, 4) as p}<Lrow n={p.name} sub={p.ns} v={p.status} dot={p.level} cls={p.level} />{/each}
      {#if !ks.bad.length}<p class="note">{t("k8.ok")}</p>{/if}
    {:else if kube && kube.error}
      <p class="note">{kube.error === "absent" ? t("k8.absent") : kube.error}</p>
    {/if}
  </Cell>
{/if}

<Cell id="sys" span={lay.span.sys} n={lay.ix.sys} title={t("s.sys")} meta={x.h.virt === "bare-metal" ? t("y.bare") : x.h.virt}>
  <table class="dt kvt">
    <tbody>
      <tr><td class="dim">{t("y.kernel")}</td><td>{x.h.kernel} {x.h.arch}</td></tr>
      <tr><td class="dim">{t("y.booted")}</td><td>{t("y.ago", { v: I.dur(sy.uptime) })}</td></tr>
      <tr><td class="dim">{t("y.sync")}</td><td class:warnt={!sy.time_synced}>{sy.time_synced ? t("y.synced") : t("y.unsynced")}</td></tr>
      <tr><td class="dim">{t("y.reboot")}</td><td class:warnt={sy.reboot_required}>{sy.reboot_required ? t("y.reboot.req") : t("y.noreboot")}</td></tr>
      {#if x.user}<tr><td class="dim">{t("y.signed")}</td><td>{joinDot([`${x.user.user}@${x.user.tty}`, x.user.from, x.user.since])}</td></tr>{/if}
      <tr><td class="dim">{t("y.files")}</td><td>{I.num(sy.files_used)} / {I.num(sy.files_max)}</td></tr>
      {#if x.latency != null && x.hop != null}<tr id="ylat"><td class="dim">{t("y.latency")}</td><td>{x.latency} ms<span class="dim" style="margin-left:8px">{t("y.relay", { a: x.latency - x.hop, b: x.hop })}</span></td></tr>{/if}
      {#if x.fingerprint}<tr><td class="dim">{t("y.ssh")}</td><td>{x.fingerprint.slice(0, 22)}…</td></tr>{/if}
    </tbody>
  </table>
</Cell>

<Cell id="acc" span={lay.span.acc} n={lay.ix.acc} title={t("s.acc")} meta={t("acc.n", { a: x.caps.filter(a => a.state === "available").length, b: x.caps.length })}>
  <table class="dt">
    <tbody>{#each [...x.locked, ...x.rooted] as a (a.id)}<tr data-cap={a.id} data-state={a.state}><td class="an">{a.label}{#if a.note}<i>{a.note}</i>{/if}</td><td class="r" style="width:190px"><span class="tag xs" class:accent={a.state === "available"}>{a.state === "available" ? a.via : a.text}</span></td></tr>{/each}</tbody>
  </table>
</Cell>

<style>
  .chev { display: inline-block; transition: transform var(--dur) var(--ease); }
  .chev.turn { transform: rotate(90deg); }
  .bad { color: var(--warn); font-weight: 600; }
  .warnt { color: var(--warn); }
  .kvt td:first-child { width: 128px; }
  .kf { margin-bottom: 8px; }
  .an i:not(.dot) { font-style: normal; color: var(--ink-3); font-size: var(--text-label); margin-left: 6px; }
  .an i.sl { display: block; margin-left: 0; overflow: hidden; text-overflow: ellipsis; }
</style>
