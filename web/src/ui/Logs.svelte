<script>
  import { tick, untrack } from "svelte";
  import { errText, t } from "../lib/i18n.svelte.js";
  import LogRows from "./LogRows.svelte";

  let { load, plain = false } = $props();
  let text = $state("");
  let lines = $state(200);
  let busy = $state(false);
  let error = $state("");
  let box = $state();
  const rows = $derived(text.split("\n").filter(l => l.trim()).map(l => ({ text: l })));

  async function run() {
    busy = true;
    try {
      text = await load(lines);
      error = "";
    } catch (e) {
      error = errText(e.message);
    }
    busy = false;
    await tick();
    if (box) box.scrollTop = box.scrollHeight;
  }

  $effect(() => {
    lines;
    load;
    untrack(run);
  });
</script>

<div class="logbar">
  <nav class="seg">{#each [200, 1000] as k}<button type="button" class:on={lines === k} onclick={() => (lines = k)}>{t("more.lines", { n: k })}</button>{/each}</nav>
  <button type="button" class="btn btn-secondary btn-sm" class:m-busy={busy} onclick={run}>{t("more.refresh")}</button>
  <span class="err">{error}</span>
</div>
{#if plain || !rows.length}
  <pre class="logs" bind:this={box}>{text.trim() ? text : busy ? "" : t("more.nologs")}</pre>
{:else}
  <div class="logs rows" bind:this={box}><LogRows lines={rows} /></div>
{/if}

<style>
  .logbar { display: flex; align-items: center; gap: 8px; margin: 12px 0 6px; flex-wrap: wrap; }
  .err { color: var(--down); font-size: var(--text-label); }
  .logs { margin: 0; padding: 10px 12px; min-height: 64px; max-height: min(52vh, 460px); overflow: auto; background: var(--surface); font: 400 12px/1.5 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; }
  .rows { padding: 0; font-family: var(--font-ui); }
</style>
