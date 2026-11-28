<script>
  import Wheel from "./Wheel.svelte";
  import { ruleOf, setRule } from "../lib/alerts.svelte.js";
  import { RuleNote } from "#mode";
  import { fmt, loc, t } from "../lib/i18n.svelte.js";

  let { server, rule, item = null, usual = true } = $props();
  const STEPS = { cpu: [50, 60, 70, 75, 80, 85, 90, 95], mem: [50, 60, 70, 75, 80, 85, 90, 95], disk: [50, 60, 70, 75, 80, 85, 90, 95], temp: [5, 10, 15, 20, 25, 30] };
  const I = $derived(fmt());
  const cur = $derived(ruleOf(server, rule, item, usual));
  const steps = $derived(STEPS[rule] || null);
  const items = $derived(steps ? steps.map(n => ({ n, label: rule === "temp" ? t("below", { n }) : I.pct(n) })) : []);
  const set = change => setRule(server, rule, change, item);
</script>

<div class="arule" class:card={item == null} data-rule={rule} data-item={item}>
  <div class="prow">
    <span>{t("t.alerts")}</span>
    {#if steps && cur.on}
      {#key loc.I.lang}<div class="wheelbox pw"><Wheel id="" {items} index={Math.max(0, steps.indexOf(cur.v))} onpick={it => it.n !== cur.v && set({ v: it.n })} /></div>{/key}
    {/if}
    <button type="button" class="tg" class:on={cur.on} aria-label={t("t.alerts")} role="switch" aria-checked={cur.on} onclick={() => set({ on: !cur.on })}><i></i></button>
  </div>
  {#if RuleNote}<RuleNote {server} />{/if}
</div>

<style>
  .arule.card { padding: 4px 14px; }
  .arule:not(.card) .prow { min-height: 34px; }
  .arule:not(.card) .prow > span { font-size: var(--text-label); color: var(--ink-3); }
  .arule .prow > span { flex: 1; }
</style>
