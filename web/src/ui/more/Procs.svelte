<script>
  import Grid from "../Grid.svelte";
  import Facts from "../Facts.svelte";
  import Act from "../Act.svelte";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { loadView, viewOf, watchView } from "../../lib/view.svelte.js";
  import { goneOf } from "../../lib/alerts.svelte.js";

  let { server, x, query } = $props();
  const I = $derived(fmt());
  const v = $derived(viewOf(server.id, "procs"));
  const rows = $derived.by(() => {
    if (!v || !v.data) return x ? x.procs.top || [] : [];
    const have = new Set(v.data.procs.map(p => p.comm));
    return [...goneOf(server, "proc", have).map(name => ({ ghost: true, pid: 0, user: "", cpu_pct: 0, mem_pct: 0, rss: 0, elapsed_s: 0, comm: name, args: name })), ...v.data.procs];
  });
  const num = (p, text) => (p.ghost ? "—" : text);
  const age = p => () => (v && v.data && v.at ? String(Math.round(p.elapsed_s + (Date.now() - v.at) / 1000)) : "");
  let sort = $state({ k: "cpu", dir: -1 });
  const args = p => p.args.replace(/^\S+\s?/, "");
  const cols = $derived([
    { k: "pid", label: t("c.pid"), w: 78, r: true, dim: true, val: p => p.pid, text: p => num(p, p.pid) },
    { k: "user", label: t("c.user"), w: 120, dim: true, tagcol: true, text: p => p.user },
    { k: "cpu", label: t("c.cpu"), w: 76, mw: 62, m: 2, r: true, val: p => p.cpu_pct, text: p => num(p, I.num(p.cpu_pct, 1)) },
    { k: "memp", label: t("c.mempct"), w: 76, r: true, val: p => p.mem_pct, text: p => num(p, I.num(p.mem_pct, 1)) },
    { k: "rss", label: t("c.mem"), w: 96, mw: 78, m: 3, r: true, val: p => p.rss, text: p => num(p, I.size(p.rss)) },
    { k: "time", label: t("c.time"), w: 110, r: true, dim: true, val: p => p.elapsed_s, text: p => num(p, I.dur(p.elapsed_s)) },
    { k: "cmd", label: t("c.cmd"), m: 1, text: p => p.comm, sub: p => (p.ghost ? t("gone.proc") : args(p)), warn: p => p.ghost },
  ]);

  const NICE = [-10, -5, 0, 5, 10, 19];
  let picks = $state({});
  const pickOf = p => picks[p.pid] ?? (NICE.includes(p.ni) ? p.ni : 0);
  const niceTag = n => (n < 0 ? { label: t("pr.root"), cls: "warn" } : n === 0 ? { label: t("pr.normal"), cls: "" } : n === 19 ? { label: t("pr.lowest"), cls: "" } : null);

  $effect(() => watchView(server.id, "procs"));
</script>

<div class="mhead"><span id="pcount">{x ? t("p.summary", { p: I.num(x.procs.count), t: I.num(x.procs.threads), z: x.procs.zombies }) : ""}</span><span class="err">{v && v.error && !v.data ? errText(v.error, server) : ""}</span></div>
<Grid id="pgrid" {cols} {rows} loading={!v || (!v.data && !v.error)} alert={{ server, kind: "proc", item: p => p.comm, usual: () => false }} rowKey={p => (p.ghost ? "gone:" + p.comm : p.pid)} bind:sort {query} text={p => `${p.pid} ${p.user} ${p.args}`} tag={p => (p.ghost ? { k: "!gone", label: t("gone.proc"), cls: "warn", m: "gone" } : { k: p.user, label: p.user })}>
  {#snippet detail(p)}
    <p class="cmdline">{p.args}</p>
    <Facts pairs={[[t("c.pid"), p.pid], [t("c.user"), p.user], [t("c.cpu"), I.num(p.cpu_pct, 1)], [t("c.mempct"), I.num(p.mem_pct, 1)], [t("c.mem"), I.size(p.rss)], [t("c.time"), I.dur(p.elapsed_s)], [t("c.nice"), p.ni ?? "—"]]} />
    <Act {server} actions={[{ kind: "proc.term", label: t("act.term"), danger: true }, { kind: "proc.kill", label: t("act.kill"), danger: true }].map(a => ({ ...a, a: p.pid, c: age(p), sudo: server.user !== "root" && p.user !== server.user }))} ondone={() => loadView(server.id, "procs", true)} />
    {#if !p.ghost}
      {@const n = pickOf(p)}
      {@const tag = niceTag(n)}
      <div class="pnice">
        <span class="plab">{t("pr.title")}</span>
        <nav class="seg" id="pnice">{#each NICE as k}<button type="button" data-n={k} class:on={n === k} onclick={() => (picks = { ...picks, [p.pid]: k })}>{k}</button>{/each}</nav>
        {#if tag}<span class="tag xs {tag.cls}">{tag.label}</span>{/if}
      </div>
      {#key p.pid + ":" + n}
        <Act {server} actions={[{ kind: "proc.renice", label: t("act.renice"), a: p.pid, b: String(n), c: age(p), sudo: server.user !== "root" && (p.user !== server.user || n < (p.ni ?? 0)) }]} ondone={() => loadView(server.id, "procs", true)} />
      {/key}
    {/if}
  {/snippet}
</Grid>

<style>
  .cmdline { margin: 0 0 12px; font: 400 12px/1.6 var(--font-mono); overflow-wrap: anywhere; }
  .pnice { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 16px; }
  .plab { font-size: var(--text-label); color: var(--ink-2); }
  .pnice .seg { max-width: 100%; overflow-x: auto; }
  .pnice .seg button { padding: 5px 12px; }
  .pnice .tag.warn { color: var(--warn); }
</style>
