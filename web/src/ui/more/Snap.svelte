<script>
  import Grid from "../Grid.svelte";
  import Facts from "../Facts.svelte";
  import Act from "../Act.svelte";
  import JournalCard from "../JournalCard.svelte";
  import Hist from "../Hist.svelte";
  import { data } from "../../lib/store.svelte.js";
  import { fmt, t } from "../../lib/i18n.svelte.js";
  import { pctOf } from "../../lib/util.js";
  import { joinDot } from "../../lib/adapt.js";
  import { joinGroupCommand } from "../../lib/group.js";
  import { sudoOff } from "../../lib/sudo.js";
  import { loadView, viewOf, watchView } from "../../lib/view.svelte.js";

  let { server, x, kind, query, onrun = null } = $props();
  const I = $derived(fmt());
  let sort = $state(null);
  let sort2 = $state(null);
  const addrs = f => f.addrs.map(a => `${a.addr}/${a.prefix}`).join(", ");
  const ifCols = $derived([
    { k: "name", label: t("c.name"), w: 170, m: 1, dot: f => (f.state === "up" ? "ok" : "idle"), text: f => f.name },
    { k: "type", label: t("c.type"), w: 100, dim: true, tagcol: true, text: f => t("cls." + f.cls) },
    { k: "addr", label: t("c.addr"), text: addrs },
    { k: "mac", label: t("c.mac"), w: 150, dim: true, text: f => f.mac || "" },
    { k: "link", label: t("c.link"), w: 70, dim: true, val: f => f.speed || 0, text: f => (f.speed ? x.speedText(f.speed) : "") },
    { k: "in", label: t("c.in"), w: 96, mw: 82, m: 2, r: true, val: f => f.rx_bps, text: f => I.size(f.rx_bps, true) },
    { k: "out", label: t("c.out"), w: 96, mw: 82, m: 3, r: true, val: f => f.tx_bps, text: f => I.size(f.tx_bps, true) },
    { k: "total", label: t("c.total"), w: 96, r: true, dim: true, val: f => f.rx_total + f.tx_total, text: f => I.size(f.rx_total + f.tx_total) },
    { k: "errs", label: t("c.errors"), w: 76, r: true, dim: true, val: f => f.errs, text: f => I.num(f.errs), warn: f => f.errs > 0 },
    { k: "drops", label: t("c.drops"), w: 76, r: true, dim: true, val: f => f.drops, text: f => I.num(f.drops) },
  ]);
  const fsCols = $derived([
    { k: "mount", label: t("c.mount"), m: 1, text: f => f.mount },
    { k: "type", label: t("c.type"), w: 90, dim: true, tagcol: true, text: f => f.fs_type },
    { k: "source", label: t("c.source"), dim: true, text: f => f.source },
    { k: "bar", label: "", w: 90, mw: 78, m: 1.5, bar: f => f.pct, val: f => f.pct, warn: f => f.pct > 85 },
    { k: "pct", label: "%", w: 60, mw: 52, m: 2, r: true, val: f => f.pct, text: f => I.pct(f.pct), warn: f => f.pct > 85 },
    { k: "used", label: t("c.used"), w: 96, mw: 78, m: 3, r: true, val: f => f.used, text: f => I.size(f.used) },
    { k: "free", label: t("c.free"), w: 96, r: true, val: f => f.free, text: f => I.size(f.free) },
    { k: "size", label: t("c.size"), w: 96, r: true, dim: true, val: f => f.size, text: f => I.size(f.size) },
    { k: "inodes", label: t("c.inodes"), w: 76, r: true, dim: true, val: f => f.inodes, text: f => I.pct(f.inodes) },
  ]);
  const units = $derived(x.sv ? [...x.sv.failed.map(u => ({ ...u, bad: true })), ...x.sv.top] : []);
  const svcCols = $derived([
    { k: "unit", label: t("c.unit"), m: 1, dot: u => (u.bad ? "down" : "ok"), text: u => u.unit, sub: u => u.desc || "" },
    { k: "state", label: t("c.state"), w: 130, mw: 90, m: 2, val: u => (u.bad ? 0 : 1), text: u => (u.bad ? u.sub || u.active : ""), warn: u => u.bad },
    { k: "cpu", label: t("c.cpu"), w: 80, mw: 60, m: 3, r: true, val: u => u.cpu_pct || 0, text: u => (u.bad ? "" : I.num(u.cpu_pct, 1)) },
    { k: "mem", label: t("c.mem"), w: 100, mw: 78, m: 4, r: true, val: u => u.mem_bytes || 0, text: u => (u.bad ? "" : I.size(u.mem_bytes)) },
  ]);
  const temps = $derived(x.allTemps || []);
  const tempCols = $derived([
    { k: "label", label: t("c.name"), m: 1, text: s => s.label },
    { k: "chip", label: t("c.chip"), w: 190, dim: true, text: s => s.chip || "" },
    { k: "bar", label: "", w: 90, mw: 78, m: 1.5, bar: s => pctOf(s.c - 20, s.limit - 20), val: s => s.c, warn: s => !!s.status },
    { k: "c", label: t("c.temp"), w: 90, mw: 76, m: 2, r: true, val: s => s.c, text: s => I.num(s.c, 1) + " °C", warn: s => !!s.status },
    { k: "limit", label: t("c.limit"), w: 80, mw: 60, m: 3, r: true, dim: true, val: s => s.limit, text: s => Math.round(s.limit) + "°" },
  ]);
  const others = $derived([...x.fans.map(f => ({ id: "f" + f.name + f.where, name: f.name, sub: f.where, v: `${I.num(f.rpm)} ${t("rpm")}`, n: f.rpm })), ...(x.power || []).map(p => ({ id: "p" + p.label, name: p.label, sub: t("s.power"), v: `${I.num(p.watts, 1)} W`, n: p.watts }))]);
  const otherCols = $derived([
    { k: "name", label: t("s.fans"), m: 1, text: o => o.name, sub: o => o.sub },
    { k: "v", label: "", w: 130, mw: 110, m: 2, r: true, val: o => o.n, text: o => o.v },
  ]);
  const root = $derived(server.user === "root");
  const unitActs = u => (u.bad ? [{ kind: "unit.start", label: t("act.start") }, { kind: "unit.restart", label: t("act.restart") }] : [{ kind: "unit.restart", label: t("act.restart") }, { kind: "unit.reload", label: t("act.reload") }, { kind: "unit.stop", label: t("act.stop"), danger: true }]).map(a => ({ ...a, a: u.unit, sudo: !root }));
  const zv = $derived(kind === "ds" ? viewOf(server.id, "zfs") : null);
  const snaps = $derived(zv && zv.data ? zv.data.snaps : []);
  const reloadSnaps = () => loadView(server.id, "zfs", true);
  let sort3 = $state(null);
  let snapName = $state({});
  const stamp = () => {
    const d = new Date();
    return `orbit-${d.getFullYear()}${p2(d.getMonth() + 1)}${p2(d.getDate())}-${p2(d.getHours())}${p2(d.getMinutes())}`;
  };
  const nameFor = v => snapName[v.name] ?? stamp();
  const snapCols = $derived([
    { k: "name", label: t("zf.snap"), m: 1, text: z => z.name.slice(z.name.indexOf("@") + 1), sub: z => z.name.slice(0, z.name.indexOf("@")) },
    { k: "used", label: t("c.used"), w: 96, mw: 80, m: 2, r: true, val: z => z.used, text: z => I.size(z.used) },
    { k: "created", label: t("c.created"), w: 170, mw: 110, m: 3, r: true, dim: true, val: z => z.created, text: z => (z.created ? new Date(z.created * 1000).toLocaleString([], { dateStyle: "short", timeStyle: "short" }) : "") },
  ]);
  $effect(() => {
    if (kind === "ds") return watchView(server.id, "zfs");
  });
  const p2 = n => String(n).padStart(2, "0");
  const joinGroup = g => onrun(joinGroupCommand(g), t("a.group", { g }));
  const cores = $derived.by(() => {
    const D = data.get(server.id);
    return x.c.cores.map((k, i) => ({ ...k, i, mhz: x.c.freq_mhz[i], hist: (D && D.cores[i]) || [] }));
  });
  const shown = $derived(query.trim() ? cores.filter(k => String(k.i) === query.trim()) : cores);
  const m = $derived(x.m);
  const parts = $derived([
    [t("k.used"), m.used, m.total], [t("k.cache"), m.cache, m.total], [t("k.buffers"), m.buffers, m.total], m.arc && [t("k.arc"), m.arc.size, m.total],
    [t("k.shared"), m.shared, m.total], [t("k.slab"), m.slab, m.total], [t("k.dirty"), m.dirty, m.total], [t("k.availp"), m.available_incl_arc, m.total],
    m.swap_total ? [t("k.swap"), m.swap_used, m.swap_total] : null,
  ].filter(Boolean).map(([name, size, of]) => ({ name, size, pct: pctOf(size, of) })));
  const partCols = $derived([
    { k: "name", label: t("c.name"), w: 200, m: 1, text: r => r.name },
    { k: "bar", label: "", w: 96, mw: 78, m: 1.5, bar: r => r.pct, val: r => r.pct },
    { k: "size", label: t("c.size"), w: 110, mw: 90, m: 2, r: true, val: r => r.size, text: r => I.size(r.size) },
    { k: "pct", label: "%", w: 80, mw: 60, m: 3, r: true, dim: true, val: r => r.pct, text: r => I.pct(r.pct, 1) },
    { k: "pad", label: "", text: () => "" },
  ]);
  const hogCols = $derived([
    { k: "cmd", label: t("s.bymem"), m: 1, text: p => p.comm, sub: p => p.user },
    { k: "rss", label: t("c.mem"), w: 110, mw: 90, m: 2, r: true, val: p => p.rss, text: p => I.size(p.rss) },
    { k: "pct", label: "%", w: 80, mw: 60, m: 3, r: true, dim: true, val: p => p.mem, text: p => I.num(p.mem, 1) },
  ]);
  const maxDs = $derived(Math.max(1, ...(x.allDatasets || []).map(v => v.used)));
  const dsCols = $derived([
    { k: "name", label: t("c.name"), m: 1, text: v => v.name },
    { k: "bar", label: "", w: 90, mw: 78, m: 1.5, bar: v => pctOf(v.used, maxDs), val: v => v.used },
    { k: "used", label: t("c.used"), w: 96, mw: 80, m: 2, r: true, val: v => v.used, text: v => I.size(v.used) },
    { k: "snap", label: t("c.snap"), w: 96, mw: 80, m: 3, r: true, dim: true, val: v => v.used_by_snapshots || 0, text: v => I.size(v.used_by_snapshots || 0) },
    { k: "ratio", label: t("c.ratio"), w: 70, r: true, val: v => v.compressratio || 1, text: v => I.num(v.compressratio || 1, 2) + "×" },
    { k: "comp", label: t("c.comp"), w: 90, dim: true, text: v => v.compression || "" },
    { k: "mount", label: t("c.mount"), w: 260, dim: true, text: v => v.mountpoint || "" },
  ]);
</script>

{#if kind === "cpu"}
  <div class="vital" class:warn={x.c.total.pct >= 97} id="cpuv"><Hist vals={x.hist.cpu} /><span class="lb">{t("v.cpu")}</span><span class="nm">{I.num(x.c.total.pct, 1)}<em>%</em></span><span class="sb"><b>{t("load", { v: I.num(x.c.load[0] || 0, 1) })}</b><br />{t("cores", { n: x.h.cores })}</span></div>
  <section class="card mcard pad"><Facts pairs={[[t("c.model"), x.cpuModel], [t("cores", { n: x.h.cores }), `${x.h.cores}C/${x.h.threads}T`], ["%", I.pct(x.c.total.pct, 1)], [t("k.load"), x.c.load.map(v => I.num(v, 2)).join(" ")], [t("k.iowait"), I.pct(x.c.total.iowait, 1)], x.c.psi && [t("k.pressure"), I.pct(x.c.psi.some_avg10, 1)], ["ctx/s", I.num(x.c.ctxt_rate)], ["irq/s", I.num(x.c.intr_rate)]]} /></section>
  <div class="vgrid" id="cores">
    {#each shown as k (k.i)}
      <div class="vital" class:warn={k.pct >= 97} data-core={k.i}><Hist vals={k.hist} /><span class="lb">{k.i}</span><span class="nm">{I.num(k.pct, 1)}<em>%</em></span><span class="sb"><b>{k.mhz ? `${I.num(k.mhz)} MHz` : "—"}</b><br />{t("k.user")} {I.pct(k.user)} · {t("k.system")} {I.pct(k.system)}</span></div>
    {/each}
  </div>
{:else if kind === "mem"}
  <div class="vital" id="memv"><Hist vals={x.hist.mem} /><span class="lb">{t("v.mem")}</span><span class="nm">{I.num(x.memP)}<em>%</em></span><span class="sb"><b>{I.size(m.used)}</b><br />{t("of", { v: I.size(m.total) })}</span></div>
  <section class="card mcard pad"><Facts pairs={[[t("c.total"), I.size(m.total)], [t("k.used"), `${I.size(m.used)} · ${I.pct(x.memP)}`], [t("k.availp"), I.size(m.available_incl_arc)], [t("k.swap"), `${I.size(m.swap_used)} / ${I.size(m.swap_total)}`], [t("k.swapio"), `${I.size(m.swap_in_rate, true)} / ${I.size(m.swap_out_rate, true)}`], m.psi && [t("k.pressure"), I.pct(m.psi.some_avg10, 2)], m.cgroup_max && ["cgroup", `${I.size(m.cgroup_used || 0)} / ${I.size(m.cgroup_max)}`]]} /></section>
  <section class="card mcard"><Grid id="sgrid" cols={partCols} rows={parts} rowKey={r => r.name} bind:sort {query} text={r => r.name} /></section>
  {#if x.byMem.length}<section class="card mcard"><Grid id="sgrid2" cols={hogCols} rows={x.byMem.slice(0, 20)} rowKey={p => p.pid} bind:sort={sort2} {query} text={p => `${p.comm} ${p.user}`} /></section>{/if}
{:else if kind === "ifs"}
  <Grid id="sgrid" cols={ifCols} rows={x.ifaces} rowKey={f => f.name} bind:sort {query} text={f => `${f.name} ${f.cls} ${addrs(f)} ${f.mac || ""}`} tag={f => ({ k: f.cls, label: t("cls." + f.cls) })} alert={{ server, kind: "iface", item: f => f.name, usual: () => false }}>
    {#snippet detail(f)}
      <Facts pairs={[[t("c.addr"), addrs(f)], [t("c.mac"), f.mac], [t("c.mtu"), f.mtu], [t("c.link"), f.speed ? x.speedText(f.speed) + (f.duplex ? " " + f.duplex : "") : ""], [t("c.driver"), f.driver], [t("c.model"), f.nic_model], [t("c.in"), `${I.size(f.rx_bps, true)} · ${I.size(f.rx_total)}`], [t("c.out"), `${I.size(f.tx_bps, true)} · ${I.size(f.tx_total)}`], [t("c.errors"), I.num(f.errs)], [t("c.drops"), I.num(f.drops)], ["→", f.master], [t("c.networks"), f.docker_network || (f.members || []).join(", ")]]} />
    {/snippet}
  </Grid>
{:else if kind === "fs"}
  <div class="mhead"><span>{t("nmounts", { n: x.fs.filter(f => f.network).length })}</span></div>
  <Grid id="sgrid" cols={fsCols} rows={x.fs} rowKey={f => f.mount} bind:sort {query} text={f => `${f.mount} ${f.fs_type} ${f.source}`} tag={f => ({ k: f.fs_type, label: f.fs_type })} alert={{ server, kind: "disk", item: f => f.mount, usual: f => !f.network }}>
    {#snippet detail(f)}
      <Facts pairs={[[t("c.mount"), f.mount], [t("c.type"), f.fs_type], [t("c.source"), f.source], [t("c.used"), `${I.size(f.used)} · ${I.pct(f.pct)}`], [t("c.free"), I.size(f.free)], [t("c.size"), I.size(f.size)]]} />
    {/snippet}
  </Grid>
{:else if kind === "svc"}
  <div class="mhead"><span>{x.sv && x.sv.failed.length ? t("nfailed", { n: x.sv.failed.length }) : t("allrun")}</span></div>
  <Grid id="sgrid" cols={svcCols} rows={units} rowKey={u => (u.bad ? "!" : "") + u.unit} bind:sort {query} text={u => `${u.unit} ${u.desc || ""}`} alert={{ server, kind: "svc", item: u => u.unit }}>
    {#snippet detail(u)}
      <Facts pairs={[[t("c.unit"), u.unit], [t("c.desc"), u.desc], [t("c.state"), u.bad ? joinDot([u.active, u.sub]) : ""]]} />
      <Act {server} actions={unitActs(u)} />
      <div class="ujc"><JournalCard {server} id="ujcard" fixed={"u:" + u.unit} onfix={onrun && !sudoOff(server) ? joinGroup : null} /></div>
    {/snippet}
  </Grid>
{:else if kind === "sen"}
  <div class="mhead"><span>{x.hot ? `${x.hot.short} · ${t("below", { n: Math.round(x.hot.gap) })}` : ""}</span></div>
  <Grid id="sgrid" cols={tempCols} rows={temps} rowKey={s => s.id} bind:sort {query} text={s => `${s.label} ${s.chip || ""}`} alert={{ server, kind: "temp", item: s => s.id, usual: s => s.usual }}>
    {#snippet detail(s)}
      <Facts pairs={[[t("c.name"), s.label], [t("c.chip"), s.chip], [t("c.temp"), I.num(s.c, 1) + " °C"], [t("c.limit"), Math.round(s.limit) + "°"]]} />
    {/snippet}
  </Grid>
  {#if others.length}<div class="gap"></div><Grid id="sgrid2" cols={otherCols} rows={others} rowKey={o => o.id} bind:sort={sort2} {query} text={o => `${o.name} ${o.sub}`} />{/if}
{:else if kind === "ds"}
  <div class="mhead"><span>{t("nds", { n: x.datasetCount })}</span></div>
  <Grid id="sgrid" cols={dsCols} rows={x.allDatasets || []} rowKey={v => v.name} bind:sort {query} text={v => `${v.name} ${v.mountpoint || ""}`}>
    {#snippet detail(v)}
      <Facts pairs={[[t("c.name"), v.name], [t("c.mount"), v.mountpoint], [t("c.used"), I.size(v.used)], [t("c.snap"), I.size(v.used_by_snapshots || 0)], [t("c.comp"), v.compression]]} />
      {#if zv && zv.data && !zv.data.error}
        <div class="zsnap">
          <label class="field"><input class="zname" aria-label={t("zf.name")} autocomplete="off" autocapitalize="off" spellcheck="false" value={nameFor(v)} oninput={e => (snapName = { ...snapName, [v.name]: e.target.value })} /></label>
          <Act {server} actions={[{ kind: "zfs.snap", label: t("zf.create"), a: v.name, b: nameFor(v).trim() }]} ondone={reloadSnaps} />
        </div>
      {/if}
    {/snippet}
  </Grid>
  {#if snaps.length}
    <div class="gap"></div>
    <div class="mhead"><span id="zcount">{t("zf.count", { n: snaps.length })}</span></div>
    <Grid id="zgrid" cols={snapCols} rows={snaps} rowKey={z => z.name} bind:sort={sort3} {query} text={z => z.name}>
      {#snippet detail(z)}
        <Facts pairs={[[t("zf.snap"), z.name], [t("c.used"), I.size(z.used)], [t("c.created"), z.created ? new Date(z.created * 1000).toLocaleString() : ""]]} />
        <Act {server} actions={[{ kind: "zfs.rollback", label: t("zf.rollback"), danger: true, a: z.name }, { kind: "zfs.destroy", label: t("zf.destroy"), danger: true, a: z.name }]} ondone={reloadSnaps} />
      {/snippet}
    </Grid>
  {/if}
{/if}

<style>
  .gap { height: 18px; }
  .ujc { margin: 14px -8px 0; }
  .zsnap { display: flex; flex-wrap: wrap; align-items: flex-end; gap: 0 8px; margin-top: 14px; max-width: 560px; }
  .zsnap .field { flex: 1 1 220px; min-width: 0; height: 32px; margin-top: 12px; background: var(--fill); }
  .zsnap :global(.acts) { flex: none; }
  .zsnap :global(.abox) { flex: 1 0 100%; }
  @media (max-width: 700px) {
    .zsnap .field { height: 38px; }
    .zsnap .field input { font-size: 16px; }
  }
  .vgrid { display: grid; grid-template-columns: repeat(auto-fill, minmax(280px, 1fr)); gap: 6px; }
</style>
