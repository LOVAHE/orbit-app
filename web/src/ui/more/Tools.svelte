<script>
  import Grid from "../Grid.svelte";
  import Facts from "../Facts.svelte";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { loadView, viewOf, watchView } from "../../lib/view.svelte.js";
  import { leavePkg, runs, startPkg, stopPkg, cancelStop, watchPkg, detach } from "../../lib/pkgrun.svelte.js";
  import CastBox from "../CastBox.svelte";
  import PortAct from "./PortAct.svelte";
  import { goneOf } from "../../lib/alerts.svelte.js";
  import { openEditor } from "../../lib/cfgedit.svelte.js";
  import { installCommand } from "../../lib/launch.js";
  import Act from "../Act.svelte";
  import { sudoOff } from "../../lib/sudo.js";

  let { server, x, kind, query, onrun = null } = $props();
  const I = $derived(fmt());
  const view = $derived({ ports: "ports", jobs: "jobs", sec: "security" }[kind]);
  const v = $derived(viewOf(server.id, view));
  const d = $derived(v && v.data);
  let sort = $state(null);
  const portKey = p => `${p.proto}/${p.port}`;
  const ports = $derived.by(() => {
    if (!d || kind !== "ports") return [];
    const have = new Set(d.ports.map(portKey));
    const gone = goneOf(server, "port", have).map(it => ({ ghost: true, proto: it.split("/")[0], port: +it.split("/")[1], addr: "—", process: "", pid: null, scope: "gone" }));
    return [...gone, ...d.ports];
  });
  const scope = p => (p.ghost ? { k: "gone", label: t("gone.port"), cls: "warn", m: "gone" } : p.scope === "all" ? { k: "all", label: t("pt.all"), cls: "warn", m: "exposed" } : p.scope === "local" ? { k: "local", label: t("pt.local"), m: "local" } : { k: "addr", label: t("pt.addr"), m: "bound" });
  const portCols = $derived([
    { k: "port", label: t("c.port"), w: 230, m: 1, val: p => p.port, text: p => p.port, warn: p => p.ghost },
    { k: "proto", label: t("c.proto"), w: 90, dim: true, text: p => p.proto.toUpperCase() },
    { k: "addr", label: t("c.addr"), w: 280, dim: true, text: p => p.addr },
    { k: "proc", label: t("c.proc"), m: 2, mw: 120, text: p => p.process || "—", sub: p => (p.pid ? String(p.pid) : "") },
  ]);
  const group = j => (j.kind === "timer" ? { k: "timer", label: t("jb.timer") } : j.source === "crontab" ? { k: "user", label: "crontab" } : { k: "sys", label: "cron.d" });
  const jobCols = $derived([
    { k: "cmd", label: t("c.cmd"), m: 1, text: j => j.command },
    { k: "sched", label: t("c.sched"), w: 150, mw: 110, m: 2, text: j => j.schedule || j.next.replace(/^\S+ /, "").replace(/ \S+$/, "") },
    { k: "user", label: t("c.user"), w: 90, dim: true, text: j => j.user },
    { k: "source", label: t("c.source"), w: 230, dim: true, text: j => j.source },
    { k: "last", label: t("c.last"), w: 220, dim: true, text: j => j.last },
  ]);
  const upCols = $derived([
    { k: "name", label: t("c.name"), m: 1, text: u => u.name },
    { k: "version", label: t("c.version"), w: 260, mw: 130, m: 2, text: u => u.version },
    { k: "from", label: "", w: 260, dim: true, text: u => u.from },
  ]);
  const days = ts => Math.floor((Date.now() / 1000 - ts) / 86400);
  const checks = $derived.by(() => {
    if (!d || kind !== "sec") return [];
    const sec = d.upgrades.filter(u => u.security).length;
    const root = d.root_login;
    return [
      d.sshd_readable ? [t("sc.pw"), d.password_login ? t("sc.on") : t("sc.off"), d.password_login ? "warn" : "ok"] : [t("sc.pw"), t("sc.unread"), "idle"],
      d.sshd_readable && [t("sc.root"), root === "no" ? t("sc.off") : root === "yes" ? t("sc.on") : t("sc.keyonly"), root === "yes" ? "warn" : "ok"],
      d.sshd_readable && [t("sc.port"), d.ssh_ports.join(", "), "idle"],
      d.apt ? [t("sc.upd"), t("sc.updv", { n: d.upgrades.length, m: sec }), sec ? "warn" : d.upgrades.length ? "idle" : "ok"] : [t("sc.upd"), t("sc.noapt"), "idle"],
      d.auto_upgrades != null && [t("sc.auto"), d.auto_upgrades ? t("sc.on") : t("sc.off"), d.auto_upgrades ? "ok" : "warn"],
      d.apt_updated && [t("sc.fresh"), t("y.ago", { v: I.dur(days(d.apt_updated) * 86400 || 3600) }), days(d.apt_updated) > 7 ? "warn" : "ok"],
      [t("y.reboot"), d.reboot ? t("y.reboot.req") : t("y.noreboot"), d.reboot ? "warn" : "ok"],
      x && [t("y.sync"), x.sy.time_synced ? t("y.synced") : t("y.unsynced"), x.sy.time_synced ? "ok" : "warn"],
      d.fail2ban != null && ["fail2ban", d.fail2ban ? t("sc.run") : t("sc.notrun"), d.fail2ban ? "ok" : "idle"],
    ].filter(Boolean);
  });

  const run = (command, title) => onrun && onrun(installCommand(command), title);
  const pkg = $derived(runs[server.id] || null);
  const pkgBusy = $derived(!!pkg && (pkg.row.state === "run" || pkg.row.state === "wait"));
  const pkgOff = $derived(!!d && kind === "sec" && sudoOff(server) && (d.elevate === "sudo" || d.elevate === "doas"));
  const reloadSec = r => r.state === "done" && r.code === 0 && loadView(server.id, "security", true);
  const inPlace = (command, term, title) => !pkgBusy && startPkg(server, command, term, title, reloadSec, () => run(term, title));
  const live = c => (detach[server.id] === false ? null : c);
  const pkgAct = (runCmd, term, title) => (live(runCmd) ? inPlace(runCmd, term, title) : run(term, title));
  const reloadJobs = () => loadView(server.id, "jobs", true);
  const timerActs = j => [{ kind: "timer.run", label: t("jb.run"), a: j.source }, j.active ? { kind: "timer.disable", label: t("jb.disable"), danger: true, a: j.source } : { kind: "timer.enable", label: t("jb.enable"), a: j.source }];
  const reboot = $derived(d && kind === "sec" ? [{ kind: "host.reboot", label: t("sa.reboot"), danger: !!d.reboot, end: true, a: d.reboot_with || "shutdown", b: d.elevate || "", sudo: server.user !== "root", seen: true }] : []);

  $effect(() => watchView(server.id, view));
  $effect(() => {
    if (kind !== "sec") return;
    const s = server;
    watchPkg(s, reloadSec);
    return () => leavePkg(s.id);
  });
</script>

<div class="mhead"><span></span><span class="err">{v && v.error && !d ? errText(v.error, server) : ""}</span></div>
{#if !d}
  {#if !(v && v.error)}<Grid cols={kind === "ports" ? portCols : kind === "jobs" ? jobCols : upCols} rows={[]} rowKey={() => 0} tag={kind === "ports" ? scope : kind === "jobs" ? group : null} loading />{/if}
{:else if kind === "ports"}
  <Grid id="ptgrid" cols={portCols} rows={ports} alert={{ server, kind: "port", item: portKey, usual: () => false }} rowKey={p => `${p.proto}:${p.addr}:${p.port}`} bind:sort {query} text={p => `${p.port} ${p.proto} ${p.addr} ${p.process}`} tag={scope}>
    {#snippet detail(p)}
      <Facts pairs={[[t("c.port"), p.port], [t("c.proto"), p.proto.toUpperCase()], [t("c.addr"), p.addr], [t("c.proc"), p.process], [t("c.pid"), p.pid]]} />
      {#if p.pid > 1 && !p.ghost}<PortAct {server} pid={p.pid} ondone={() => loadView(server.id, "ports", true)} />{/if}
    {/snippet}
  </Grid>
{:else if kind === "jobs"}
  <Grid id="jbgrid" cols={jobCols} rows={d.jobs} rowKey={j => `${j.kind}:${j.source}:${j.schedule}:${j.command}`} bind:sort {query} text={j => `${j.command} ${j.source} ${j.user}`} tag={group}>
    {#snippet detail(j)}
      <p class="cmdline">{j.command}</p>
      <Facts pairs={[[t("c.sched"), j.schedule], [t("c.user"), j.user], [t("c.source"), j.source], [t("c.next"), j.next], [t("c.last"), j.last]]} />
      {#if j.kind === "timer"}
        <div class="jbacts"><Act {server} actions={timerActs(j)} ondone={reloadJobs} /></div>
      {:else if j.source.startsWith("/")}
        <div class="jbacts acts"><button type="button" class="btn btn-sm btn-line" data-act="cron.edit" onclick={() => openEditor(server.id, j.source)}>{t("jb.edit")}</button></div>
      {/if}
    {/snippet}
  </Grid>
{:else}
  <div class="checks" id="checks">
    {#each checks as [label, value, level]}
      <div class="lrow {level}"><span class="n"><i class="dot {level}" style="margin-right:9px"></i>{label}</span><span class="v" style="width:auto">{value}</span></div>
    {/each}
  </div>
  <div class="secbar" id="secbar">
    {#if live(d.refresh_run) || (onrun && d.refresh_command)}<button type="button" class="btn btn-sm {live(d.refresh_run) ? 'btn-secondary' : 'btn-line'}" class:m-busy={pkgBusy && pkg.title === t("sa.refresh")} disabled={pkgBusy || pkgOff} data-sec="refresh" onclick={() => pkgAct(d.refresh_run, d.refresh_command, t("sa.refresh"))}>{t("sa.refresh")}</button>{/if}
    {#if (live(d.upgrade_run) || (onrun && d.upgrade_command)) && d.upgrades.length}<button type="button" class="btn btn-sm {live(d.upgrade_run) ? 'btn-secondary' : 'btn-line'}" class:m-busy={pkgBusy && pkg.title === t("sa.upgrade")} disabled={pkgBusy || pkgOff} data-sec="upgrade" onclick={() => pkgAct(d.upgrade_run, d.upgrade_command, t("sa.upgrade"))}>{t("sa.upgrade")}</button>{/if}
    <button type="button" class="btn btn-sm btn-line" data-sec="sshd" onclick={() => openEditor(server.id, "/etc/ssh/sshd_config")}>{t("sa.sshd")}</button>
    {#if pkgOff}<span class="anote" data-sec="sudooff">{t("sd.off")}</span>{/if}
  </div>
  {#if pkg}<div class="secrun"><CastBox {server} id="secrun" row={pkg.row} term={pkg.term} title={pkg.title} onclose={() => delete runs[server.id]} onstop={() => stopPkg(server)} asking={pkg.ask} oncancel={() => cancelStop(server.id)} /></div>{/if}
  {#if d.reboot}<div class="secboot" id="secboot"><Act {server} actions={reboot} nonote={pkgOff} /></div>{/if}
  {#if d.upgrades.length}
    <div class="gap"></div>
    <Grid id="upgrid" cols={upCols} rows={d.upgrades} rowKey={u => u.name} bind:sort {query} text={u => u.name} tag={u => (u.security ? { k: "sec", label: t("sc.security"), cls: "warn", m: "warning" } : null)} detail={d.upgrades.some(u => u.run || (onrun && u.command)) ? upDetail : null} />
  {/if}
  {#if !d.reboot}<div class="secboot quiet" id="secboot"><Act {server} actions={reboot} nonote={pkgOff} /></div>{/if}
{/if}

{#snippet upDetail(u)}
  <Facts pairs={[[t("c.version"), u.from ? `${u.from} → ${u.version}` : u.version]]} />
  {#if u.run || u.command}<div class="secone"><button type="button" class="btn btn-sm {live(u.run) ? 'btn-secondary' : 'btn-line'}" disabled={pkgBusy || pkgOff} data-sec="one" onclick={() => pkgAct(u.run, u.command, `${t("sa.one")} ${u.name}`)}>{t("sa.one")}</button></div>{/if}
{/snippet}

<style>
  .checks { margin: 0 8px; max-width: 720px; }
  .secbar { display: flex; flex-wrap: wrap; gap: 6px; margin: 12px 8px 0; }
  .secbar .anote { align-self: center; color: var(--ink-2); font-size: var(--text-label); }
  .secboot { margin: 0 8px; max-width: 720px; }
  .secboot.quiet { margin-top: 22px; }
  .secone { margin-top: 10px; }
  .secrun { margin: 0 8px; max-width: 720px; }
  .jbacts { margin-top: 4px; }
  .jbacts.acts { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 12px; }
  @media (max-width: 700px) {
    .secbar :global(.btn), .secone :global(.btn) { height: 38px; }
  }
  .checks .lrow { min-height: 34px; }
  .gap { height: 18px; }
  .cmdline { margin: 0 0 12px; font: 400 12px/1.6 var(--font-mono); overflow-wrap: anywhere; }
</style>
