<script>
  import { api } from "../lib/util.js";
  import { logAction } from "../lib/alerts.svelte.js";
  import { errText, t } from "../lib/i18n.svelte.js";
  import { openTerm } from "../lib/acts.svelte.js";
  import ActTry from "./ActTry.svelte";
  import { copyText } from "../lib/shell.js";
  import { needsSudo } from "../lib/sudo.js";

  let { server, actions, ondone = null, lead = null, hold = "", nonote = false } = $props();
  let cur = $state(null);
  let busy = $state("");
  let trying = $state("");
  let res = $state(null);
  let error = $state("");
  const body = (x, step) => ({ id: server.id, kind: x.kind, a: String(x.a || ""), b: x.b || "", c: typeof x.c === "function" ? x.c() : x.c || "", sudo: !!x.sudo, ...step, ...(x.fw ? { fw: x.fw } : {}) });

  async function finish(r) {
    res = r;
    logAction(server, r.command, r.ok);
    if (ondone) await ondone(r);
  }

  async function ask(x) {
    if (busy) return;
    error = "";
    res = null;
    cur = null;
    busy = x.id || x.kind;
    try {
      const send = x.send || api;
      let r;
      if (x.tried) {
        const first = await send("/act", body(x, { dry: true }));
        if (first.info && first.info.trial) {
          trying = busy;
          r = await send("/act", body({ ...x, b: first.info.b }, { seen: first.command }));
        } else r = first;
      } else r = await send("/act", body(x, { once: true }));
      cur = { x: r.info && r.info.b ? { ...x, b: r.info.b } : x, command: r.command, info: r.info || null };
      if ("ok" in r) await finish(r);
    } catch (e) {
      cur = null;
      error = errText(e.message, server);
    }
    busy = "";
    trying = "";
  }

  async function run() {
    busy = "run";
    try {
      await finish(await (cur.x.send || api)("/act", body(cur.x, { seen: cur.command })));
    } catch (e) {
      error = errText(e.message, server);
    }
    busy = "";
  }

  const atEnd = x => !!(x.danger || x.end);
  const locked = x => needsSudo(server, x);
  const close = () => ((cur = null), (res = null));
  const copy = () => copyText(cur.command);
  const term = () => openTerm(server.id, cur.command, cur.x.label);
</script>

{#snippet one(x)}<button type="button" class="btn btn-sm {x.danger ? 'btn-danger' : 'btn-secondary'}" class:m-busy={busy === (x.id || x.kind)} data-act={x.kind} data-id={x.id || null} disabled={!!busy || !!hold || locked(x)} onclick={() => ask(x)}>{x.label}</button>{/snippet}
<div class="acts">
  {#if lead}{@render lead()}{/if}
  {#each actions.filter(x => !atEnd(x)) as x (x.id || x.kind)}{#if x.lead}<span class="alead">{@render x.lead()}{@render one(x)}</span>{:else}{@render one(x)}{/if}{/each}
  <span class="aerr">{error}</span>
  {#if trying && busy === trying}<span class="anote" data-act="try">{t("fw.try")}</span>{/if}
  {#if hold && !busy && !cur}<span class="anote" data-act="held">{hold}</span>{/if}
  {#if !nonote && actions.some(locked)}<span class="anote" data-act="sudooff">{t("sd.off")}</span>{/if}
  {#if actions.some(atEnd)}<span class="btn-end">{#each actions.filter(atEnd) as x (x.id || x.kind)}{#if x.lead}<span class="alead">{@render x.lead()}{@render one(x)}</span>{:else}{@render one(x)}{/if}{/each}</span>{/if}
</div>
{#if cur}
  <div class="abox">
    {#if cur.x.describe}{@const d = cur.x.describe(cur.info)}<div class="awhat" data-act="what"><b>{d.name}</b>{#each d.tags as g}<span class="tag xs">{g}</span>{/each}</div>{/if}
    <code class="acmd">{cur.command}</code>
    {#if cur.info && cur.info.trial && !res}<div class="anote" data-act="try">{t("fw.try")}</div>{/if}
    {#if (res || cur.info || {}).untried}<div class="anote" data-act="untried">{t({ sign: "fw.nosign", rule: "fw.norule" }[(res || cur.info).untried] || "fw.nocheck")}</div>{/if}
    {#if res}
      <div class="ares" class:bad={!res.ok}>{res.ok ? t("act.done") : t("act.failed")}</div>
      {#if res.trial}<ActTry {res} {server} {ondone} />{/if}
      {#if res.output.trim()}<pre class="aout">{res.output.trim()}</pre>{/if}
      <div class="arow">
        {#if !res.ok}<button type="button" class="btn btn-sm btn-secondary" data-act="copy" onclick={copy}>{t("app.copy")}</button><button type="button" class="btn btn-sm btn-line" data-act="term" onclick={term}>{t("act.term2")}</button>{/if}
        <span class="btn-end"><button type="button" class="btn btn-sm btn-secondary" data-act="close" onclick={close}>{t("act.close")}</button></span>
      </div>
    {:else}
      <div class="arow">
        {#if !cur.x.danger}<button type="button" class="btn btn-sm btn-primary" class:m-busy={busy === "run"} data-act="run" disabled={!!busy || !!hold} onclick={run}>{cur.x.label}</button>{/if}
        <span class="btn-end"><button type="button" class="btn btn-sm btn-secondary" onclick={close}>{t("app.cancel")}</button>{#if cur.x.danger}<button type="button" class="btn btn-sm btn-danger" class:m-busy={busy === "run"} data-act="run" disabled={!!busy || !!hold} onclick={run}>{cur.x.label}</button>{/if}</span>
      </div>
    {/if}
  </div>
{/if}

<style>
  .acts { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 12px; }
  .aerr { color: var(--down); font-size: var(--text-label); }
  .alead { display: inline-flex; align-items: center; gap: 6px; min-width: 0; }
  .abox { margin-top: 8px; padding: 10px 12px; background: var(--surface); }
  .awhat { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-bottom: 8px; min-width: 0; }
  .awhat b { min-width: 0; overflow-wrap: anywhere; }
  .acmd { display: block; font: 500 12.5px/1.5 var(--font-mono); overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; }
  .arow { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 10px; }
  .ares { margin-top: 8px; font-weight: 600; color: var(--ok); }
  .ares.bad { color: var(--down); }
  .anote { color: var(--ink-2); font-size: var(--text-label); }
  .abox .anote { display: block; margin-top: 6px; }
  .aout { margin: 6px 0 0; max-height: 180px; overflow: auto; font: 400 12px/1.5 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--ink-2); user-select: text; -webkit-user-select: text; }
  @media (max-width: 700px) {
    .acts :global(.btn), .arow :global(.btn) { height: 38px; }
  }
</style>
