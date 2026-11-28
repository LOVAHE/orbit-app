<script>
  import { tick } from "svelte";
  import { errText, t } from "../lib/i18n.svelte.js";
  import { stopAll } from "../lib/cast.svelte.js";
  import { openTerm } from "../lib/acts.svelte.js";
  import { copyText } from "../lib/shell.js";

  let { server, row, term = "", title = "", onclose = null, id = null, onstop = null, asking = "", oncancel = null } = $props();
  const REASON = { time_limit: "cast.time", output_limit: "cast.full", signal: "cast.signal", not_connected: "cast.off" };
  const running = $derived(row.state === "run" || row.state === "wait");
  const good = $derived(row.state === "done" && row.code === 0);
  const status = $derived(
    running ? t("cast.running") : good ? t("act.done") : row.state === "stopped" ? t("cast.stopped") : row.state === "done" ? `${t("act.failed")} · ${t("cast.exit", { n: row.code })}` : `${t("act.failed")} · ${REASON[row.reason] ? t(REASON[row.reason]) : errText(row.reason, server)}`,
  );
  let pre = $state(null);
  $effect(() => {
    row.out;
    if (pre) tick().then(() => pre && (pre.scrollTop = pre.scrollHeight));
  });
  const copy = () => copyText(term || row.command);
</script>

<div class="abox cbox" {id} data-state={running ? "run" : good ? "done" : row.state === "stopped" ? "stopped" : "failed"}>
  <code class="acmd">{row.command}</code>
  <div class="ares" class:bad={!running && !good} class:run={running}>{status}</div>
  {#if row.out.trim()}<pre class="aout" bind:this={pre}>{row.out.trim()}</pre>{/if}
  {#if running && asking}<code class="acmd cstop" data-act="what">{asking}</code>{/if}
  <div class="arow">
    {#if running && asking}
      <span class="btn-end"><button type="button" class="btn btn-sm btn-secondary" data-act="cancel" onclick={oncancel}>{t("app.cancel")}</button>
      <button type="button" class="btn btn-sm btn-danger" data-act="run" onclick={onstop}>{t("act.stop")}</button></span>
    {:else if running}
      <span class="btn-end"><button type="button" class="btn btn-sm btn-danger" data-act="stop" onclick={() => (onstop ? onstop() : stopAll([row]))}>{t("act.stop")}</button></span>
    {:else}
      {#if !good}<button type="button" class="btn btn-sm btn-secondary" data-act="copy" onclick={copy}>{t("app.copy")}</button><button type="button" class="btn btn-sm btn-line" data-act="term" onclick={() => openTerm(server.id, term || row.command, title)}>{t("act.term2")}</button>{/if}
      {#if onclose}<span class="btn-end"><button type="button" class="btn btn-sm btn-secondary" data-act="close" onclick={onclose}>{t("act.close")}</button></span>{/if}
    {/if}
  </div>
</div>

<style>
  .abox { margin-top: 8px; padding: 10px 12px; background: var(--surface); }
  .acmd { display: block; font: 500 12.5px/1.5 var(--font-mono); overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; }
  .arow { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 10px; }
  .cstop { margin-top: 10px; }
  .ares { margin-top: 8px; font-weight: 600; color: var(--ok); }
  .ares.run { color: var(--ink-2); }
  .ares.bad { color: var(--down); }
  .aout { margin: 6px 0 0; max-height: 220px; overflow: auto; font: 400 12px/1.5 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--ink-2); user-select: text; -webkit-user-select: text; }
  @media (max-width: 700px) {
    .arow :global(.btn) { height: 38px; }
  }
</style>
