<script>
  import { app } from "../lib/store.svelte.js";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { clearLog, dropEntry } from "../lib/alerts.svelte.js";
  import { AlertsAction, alertsOpened } from "#mode";
  import { fmt, t } from "../lib/i18n.svelte.js";

  let now = $state(Date.now());
  onMount(() => {
    alertsOpened();
    const id = setInterval(() => !document.hidden && (now = Date.now()), 1000);
    return () => clearInterval(id);
  });
  const I = $derived(fmt());
  const p2 = n => String(n).padStart(2, "0");
  function when(at, base) {
    const d = new Date(at);
    const same = (base ? new Date(base) : new Date(now)).toDateString() === d.toDateString();
    return (same ? "" : `${p2(d.getMonth() + 1)}-${p2(d.getDate())} `) + `${p2(d.getHours())}:${p2(d.getMinutes())}`;
  }
  const lasted = (from, to) => I.dur(Math.max(0, (to - from) / 1000));
  function span(e) {
    if (e.end == null) return `${when(e.at)} – ${t("al.now")} · ${lasted(e.at, now)}`;
    if (e.end === e.at) return when(e.at);
    return `${when(e.at)} – ${when(e.end, e.at)} · ${lasted(e.at, e.end)}`;
  }
  const open = $derived(app.alertLog.filter(e => e.end == null && !e.act).sort((a, b) => b.at - a.at));
  const past = $derived(app.alertLog.filter(e => e.end != null && !e.act).sort((a, b) => b.end - a.end).slice(0, 100));
</script>

{#snippet row(e)}
  <div class="arow" class:down={e.level === "down" && e.end == null} class:past={e.end != null} data-k={e.k}>
    <i class="dot {e.end == null ? e.level : 'idle'}"></i>
    <div class="am">
      <div class="a1"><b>{e.name}</b><span>{e.text}</span></div>
      <div class="a2">{span(e)}</div>
    </div>
    {#if e.end != null}<button type="button" class="rm" aria-label={t("m.remove")} onclick={() => dropEntry(e)}><Icon name="trash" size={14} /></button>{/if}
  </div>
{/snippet}

{#if open.length}
  <section class="card" id="aopen">
    <div class="card-h"><h3>{t("al.now")}</h3>{#if AlertsAction}<AlertsAction />{/if}<span class="m">{open.length}</span></div>
    {#each open as e (e.id + e.k + e.at)}{@render row(e)}{/each}
  </section>
{/if}
{#if past.length}
  <section class="card" id="apast">
    <div class="card-h"><h3>{t(open.length ? "al.past" : "t.alerts")}</h3><button type="button" class="btn btn-ghost btn-sm" id="aclear" onclick={clearLog}>{t("al.clear")}</button><span class="m">{past.length}</span></div>
    {#each past as e (e.id + e.k + e.at)}{@render row(e)}{/each}
  </section>
{/if}
{#if !open.length && !past.length}
  <section class="card">
    <div class="card-h"><h3>{t("t.alerts")}</h3></div>
    <div class="lrow"><span class="n" style="color:var(--ink-3)">{t("app.noalerts")}</span></div>
  </section>
{/if}

<style>
  .card { padding-bottom: 10px; }
  .card + .card { margin-top: 6px; }
  .card-h { align-items: center; min-height: 30px; padding-bottom: 4px; }
  #aclear { margin: 0 4px 0 auto; }
  #aclear + .m { margin-left: 0; }
  .arow { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; column-gap: 10px; min-height: 46px; padding: 5px 0; }
  .am { min-width: 0; }
  .a1 { display: flex; gap: 8px; align-items: baseline; min-width: 0; font-size: var(--text-data); }
  .a1 b { font-weight: 500; white-space: nowrap; flex: none; max-width: 50%; overflow: hidden; text-overflow: ellipsis; }
  .a1 span { color: var(--ink-2); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .a2 { margin-top: 2px; font-size: var(--text-label); color: var(--ink-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .past .a1 b { color: var(--ink-2); }
  .past .a1 span { color: var(--ink-3); }
  .down .a1 span { color: var(--down); }
  .rm { width: 32px; height: 32px; display: inline-grid; place-items: center; color: var(--ink-3); cursor: pointer; opacity: .6; transition: opacity var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease); }
  .rm:hover, .rm:active { opacity: 1; background: var(--fill); }
  @media (max-width: 700px) { .rm { width: 40px; height: 40px; margin-right: -4px; } }
</style>
