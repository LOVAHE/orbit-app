<script>
  import { onDestroy, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import { app } from "../lib/store.svelte.js";
  import { statusOf } from "../lib/alerts.svelte.js";
  import { QUIET, makeRow, runAll, stopAll } from "../lib/cast.svelte.js";
  import Wheel from "./Wheel.svelte";
  import { errText, fmt, loc, t } from "../lib/i18n.svelte.js";
  import { rise } from "./motion.js";
  import { copyText } from "../lib/shell.js";

  let { input = null, onback } = $props();
  const I = $derived(fmt());
  const given = untrack(() => (input && input.targets) || []);
  const prepared = given.some(x => typeof x.command === "string");
  const title = untrack(() => (input && input.title) || "");
  const fixed = Object.fromEntries(given.filter(x => typeof x.command === "string").map(x => [x.id, x.command]));
  const servers = $derived(prepared ? given.map(x => app.vault.servers.find(s => s.id === x.id)).filter(Boolean) : app.vault.servers);
  const ready = s => !!app.live[s.id] && app.live[s.id].state === "live";
  const sub = s => {
    const L = app.live[s.id];
    if (!L || L.state === "closed") return t("cast.off");
    if (L.error) return errText(L.error, s);
    return L.state === "live" ? "" : t("app.connecting");
  };

  let pick = $state(Object.fromEntries(untrack(() => (prepared ? given.map(x => x.id) : given.length ? given.map(x => x.id) : app.vault.servers.map(s => s.id))).map(id => [id, true])));
  let text = $state("");
  let secs = $state(30);
  const quiet = $derived(QUIET.map(n => ({ n, label: t("cast.sec", { n: I.num(n) }), major: n % 10 === 0 })));
  let phase = $state("edit");
  let rows = $state([]);
  let open = $state(null);
  let now = $state(Date.now());

  const chosen = $derived(servers.filter(s => pick[s.id] && ready(s)));
  const commandOf = s => (prepared ? fixed[s.id] : text);
  const canRun = $derived(chosen.length > 0 && (prepared || text.trim().length > 0));
  const running = $derived(rows.some(r => r.state === "run" || r.state === "wait"));
  const finished = $derived(rows.filter(r => r.state !== "run" && r.state !== "wait").length);

  const setAll = on => {
    const next = {};
    for (const s of servers) next[s.id] = on && ready(s);
    pick = next;
  };
  const toggle = s => ready(s) && (pick = { ...pick, [s.id]: !pick[s.id] });

  async function go() {
    if (!canRun || running) return;
    const list = chosen.map(s => makeRow(s, commandOf(s)));
    if (!list.length) return;
    rows = list;
    open = null;
    phase = "run";
    await runAll(rows, app.vault.servers, secs);
    phase = "done";
  }

  const stop = () => stopAll(rows);
  const edit = () => ((phase = "edit"), (rows = []), (open = null));
  const copy = r => copyText(r.out);

  $effect(() => {
    if (!running) return;
    const id = setInterval(() => (now = Date.now()), 500);
    return () => clearInterval(id);
  });

  onDestroy(() => stopAll(rows));

  const msOf = r => (r.state === "run" ? Math.max(r.ms, now - r.t0) : r.ms);
  const durOf = r => (r.state === "wait" || (!r.t0 && !r.ms) ? "" : t("cast.sec", { n: I.num(msOf(r) / 1000, 1) }));
  const dotOf = r => (r.state === "run" ? "live" : r.state === "done" ? (r.code === 0 ? "ok" : "down") : r.state === "failed" ? "down" : "idle");
  const REASON = { time_limit: "cast.time", output_limit: "cast.full", signal: "cast.signal", not_connected: "cast.off" };
  function stateOf(r) {
    if (r.state === "wait") return t("cast.wait");
    if (r.state === "run") return t("cast.running");
    if (r.state === "stopped") return t("cast.stopped");
    if (r.state === "done") return t("cast.exit", { n: r.code });
    const s = app.vault.servers.find(x => x.id === r.id);
    return REASON[r.reason] ? t(REASON[r.reason]) : errText(r.reason, s);
  }
  const SHOWN = 40;
  const linesOf = out => out.replace(/\s+$/, "").split("\n");
  const tail = out => linesOf(out).slice(-SHOWN).join("\n");
  const hidden = out => Math.max(0, linesOf(out).length - SHOWN);
</script>

<div class="wrap cwrap" in:rise>
  <header class="top">
    <button type="button" class="bkbtn" id="cback" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb">
      <div class="l1"><h1>{title || t("cast.title")}</h1></div>
      <div class="facts" id="cfacts">{t("cast.picked", { n: chosen.length })}</div>
    </div>
  </header>
  <div class="cgrid">
    <section class="card ctargets" id="ctargets">
      <div class="card-h">
        <h3>{t("t.servers")}</h3>
        {#if phase === "edit"}
          <button type="button" class="btn btn-ghost btn-sm qb" id="call" onclick={() => setAll(true)}>{t("lg.all")}</button>
          <button type="button" class="btn btn-ghost btn-sm qb" id="cnone" onclick={() => setAll(false)}>{t("cast.none")}</button>
        {/if}
        <span class="m" id="ccount">{chosen.length} / {servers.length}</span>
      </div>
      {#each servers as s (s.id)}
        <div class="trow" data-id={s.id} class:off={!ready(s)}>
          <div class="lrow">
            <span class="n"><i class="dot {statusOf(s)}" style="margin-right:8px"></i>{s.name || s.host}{#if sub(s)}<i>{sub(s)}</i>{/if}</span>
            <button type="button" class="tg" class:on={!!pick[s.id] && ready(s)} role="switch" aria-label={s.name || s.host} aria-checked={!!pick[s.id] && ready(s)} disabled={!ready(s) || phase !== "edit"} onclick={() => toggle(s)}><i></i></button>
          </div>
          {#if prepared}<code class="ccode">{fixed[s.id]}</code>{/if}
        </div>
      {/each}
    </section>

    <div class="cside">
      <section class="card" id="ccmd">
        <div class="card-h"><h3>{t("c.cmd")}</h3></div>
        {#if !prepared}
          <div class="form"><textarea id="ctext" rows="4" spellcheck="false" autocapitalize="off" autocorrect="off" autocomplete="off" disabled={phase !== "edit"} bind:value={text}></textarea></div>
        {/if}
        <div class="crow">
          <span class="clabel">{t("cast.limit")}</span>
          <div class="wheelbox pw" class:locked={phase !== "edit"}>{#key loc.I.lang}<Wheel id="climit" fine items={quiet} index={secs - 1} onpick={it => phase === "edit" && (secs = it.n)} />{/key}</div>
          {#if phase === "edit"}<button type="button" class="btn btn-primary btn-sm" id="crun" disabled={!canRun} onclick={go}>{t("cast.run")}<Icon name="send" size={13} sw={2} /></button>{/if}
        </div>
      </section>

      {#if rows.length}
        <section class="card" id="cres">
          <div class="card-h">
            <h3>{t("cast.results")}</h3>
            {#if running}
              <button type="button" class="btn btn-danger btn-sm" id="cstop" onclick={stop}><Icon name="stop" size={13} />{t("cast.stop")}</button>
            {:else if phase === "done"}
              <button type="button" class="btn btn-ghost btn-sm" id="cagain" onclick={go}>{t("cast.again")}</button>
              <button type="button" class="btn btn-ghost btn-sm" id="cedit" onclick={edit}>{t("cast.edit")}</button>
            {/if}
            <span class="m">{finished} / {rows.length}</span>
          </div>
          {#each rows as r (r.id)}
            <div class="rrow" data-id={r.id} data-state={r.state}>
              <button type="button" class="lrow rhead" class:down={r.state === "failed" || (r.state === "done" && r.code !== 0)} aria-expanded={open === r.id} onclick={() => (open = open === r.id ? null : r.id)}>
                <span class="n"><i class="dot {dotOf(r)}" style="margin-right:8px"></i>{r.name}<i class="st">{stateOf(r)}</i></span>
                <span class="v">{durOf(r)}</span>
              </button>
              {#if open === r.id}
                {#if prepared}<code class="acmd">{r.command}</code>{/if}
                <pre class="cout full">{r.out}</pre>
                <div class="arow"><button type="button" class="btn btn-sm btn-secondary" data-copy={r.id} onclick={() => copy(r)}><Icon name="copy" size={13} />{t("app.copy")}</button></div>
              {:else if r.out}
                {#if hidden(r.out)}<button type="button" class="cmore" data-more={r.id} onclick={() => (open = r.id)}>{t("cast.more", { n: I.num(linesOf(r.out).length) })}</button>{/if}
                <pre class="cout">{tail(r.out)}</pre>
              {/if}
            </div>
          {/each}
        </section>
      {/if}
    </div>
  </div>
</div>

<style>
  .card-h .qb { margin-left: auto; }
  .card-h .qb + .qb { margin-left: 0; }
  .card-h .qb ~ .m { margin-left: 6px; }
  #crun :global(svg) { margin: 0 0 0 6px; }
  .cwrap { max-width: 1360px; }
  .cgrid { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 3fr); gap: 6px; align-items: start; }
  .cside { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; min-width: 0; }
  .card-h .btn-sm { height: 24px; padding: 0 8px; font-size: 12px; }
  .card-h :global(svg) { margin-right: 6px; }
  .trow { min-width: 0; }
  .trow.off .n { color: var(--ink-3); }
  .trow .tg:disabled { opacity: 0.4; cursor: default; }
  .trow .lrow .n i { margin-left: 8px; }
  .ccode, .acmd { display: block; font: 500 12px/1.5 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--ink-2); user-select: text; -webkit-user-select: text; }
  .ccode { margin: 0 0 8px 16px; max-height: 96px; overflow: auto; }
  .form textarea { height: 120px; min-height: 64px; }
  .crow { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 10px; }
  .clabel { font-size: var(--text-label); color: var(--ink-3); }
  .locked { pointer-events: none; opacity: 0.5; }
  #crun { margin-left: auto; }
  .seg button:disabled { cursor: default; }
  .abox { margin-top: 10px; padding: 10px 12px; background: var(--fill); }
  .acmd { color: var(--ink); max-height: 240px; overflow: auto; }
  .ctags { display: flex; flex-wrap: wrap; gap: 4px; margin-top: 8px; }
  .cpair { display: grid; grid-template-columns: minmax(0, 1fr); gap: 4px; margin-bottom: 8px; }
  .cpair .tag { justify-self: start; }
  .arow { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 10px; }
  .arow .btn :global(svg) { margin-right: 6px; }
  .rrow { min-width: 0; padding-bottom: 4px; }
  .rhead { width: 100%; text-align: left; font: inherit; color: inherit; background: none; padding: 0; cursor: pointer; }
  .rhead .v { width: auto; min-width: 64px; }
  .rhead.down .n i.st { color: var(--down); }
  .cout { margin: 0 0 6px 16px; font: 400 12px/1.5 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--ink-2); user-select: text; -webkit-user-select: text; }
  .cout.full { padding: 8px 10px; margin-left: 0; background: var(--fill); color: var(--ink); }
  .cmore { display: block; margin: 0 0 4px 16px; padding: 2px 0; font-size: 12px; color: var(--accent-ink); text-align: left; }
  @media (max-width: 900px) {
    .cgrid { grid-template-columns: minmax(0, 1fr); }
  }
  @media (max-width: 700px) {
    .cwrap { padding: 0 10px calc(28px + env(safe-area-inset-bottom, 0px)); }
    .cwrap .top { padding-left: 6px; padding-right: 6px; }
    .form textarea { font-size: 16px; }
    .card-h .btn-sm { height: 30px; }
    .crow .btn, .arow .btn { height: 38px; }
    .seg button { padding: 8px 12px; }
  }
</style>
