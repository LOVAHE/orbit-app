<script>
  import Facts from "./Facts.svelte";
  import { t } from "../lib/i18n.svelte.js";
  import { toneOf } from "../lib/tones.js";

  let { id = "", lines = [], loading = false, query = "", keyOf = null } = $props();
  let open = $state(null);
  const SKEL = [62, 44, 78, 52, 70, 38, 58, 66];
  const p2 = n => String(n).padStart(2, "0");
  const clock = ts => {
    if (!ts) return "";
    const d = new Date(ts * 1000);
    const day = d.toDateString() === new Date().toDateString() ? "" : `${p2(d.getMonth() + 1)}-${p2(d.getDate())} `;
    return `${day}${p2(d.getHours())}:${p2(d.getMinutes())}:${p2(d.getSeconds())}`;
  };
  const meaning = l => (l.prio == null ? null : l.prio <= 3 ? "error" : l.prio === 4 ? "warning" : null);
  const key = (l, i) => (keyOf ? keyOf(l) : i);
  const q = $derived(query.trim().toLowerCase());
  const shown = $derived.by(() => {
    const all = lines.map((l, i) => ({ l, k: key(l, i) }));
    return q ? all.filter(({ l }) => `${l.source || ""} ${l.text}`.toLowerCase().includes(q)) : all;
  });
  function pick(k) {
    if (getSelection().toString()) return;
    open = open === k ? null : k;
  }
</script>

<div class="lrows" {id}>
  {#if loading && !lines.length}
    {#each SKEL as w}<div class="lr skr"><i style="width:{w}%"></i><i style="width:{Math.round(w / 2.4)}%"></i></div>{/each}
  {/if}
  {#each shown as { l, k } (k)}
    {@const tone = toneOf(meaning(l))}
    <button type="button" class="lr pick" class:one={!l.ts && !l.source} class:open={open === k} class:tone={!!tone} style:--lt={tone} aria-expanded={open === k} onclick={() => pick(k)}>
      <span class="lm">{l.text}</span>
      {#if l.ts || l.source}<span class="lx">{clock(l.ts)}{#if l.ts && l.source}&ensp;{/if}{l.source || ""}</span>{/if}
    </button>
    {#if open === k}
      <div class="ld">
        <p class="lt">{l.text}</p>
        {#if l.ts || l.source}<Facts pairs={[[t("c.when"), l.ts ? new Date(l.ts * 1000).toLocaleString() : ""], [t("c.source"), l.source], [t("c.unit"), l.unit], [t("c.pid"), l.pid], [t("c.pri"), l.prio]]} />{/if}
      </div>
    {/if}
  {/each}
</div>

<style>
  .lrows { display: grid; grid-template-columns: minmax(0, 1fr); }
  .lr { display: flex; flex-direction: column; justify-content: center; gap: 3px; min-height: 52px; padding: 7px 8px; border: 0; border-radius: 0; background: none; color: var(--ink); font: inherit; text-align: left; min-width: 0; transition: background var(--dur-fast) var(--ease); }
  .lr.one { min-height: 27px; padding-top: 4px; padding-bottom: 4px; }
  .lr.pick { cursor: pointer; }
  .lr.pick:hover { background: var(--fill); }
  .lr.open { background: var(--fill); }
  .lm { font: 400 12.5px/1.45 var(--font-mono); overflow-wrap: anywhere; white-space: pre-wrap; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 3; line-clamp: 3; overflow: hidden; }
  .lr.tone .lm { color: var(--lt); font-weight: 600; }
  .lx { font-size: var(--text-label); color: var(--ink-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .ld { padding: 4px 8px 14px; background: var(--fill); user-select: text; -webkit-user-select: text; }
  .lt { margin: 0 0 12px; font: 400 12px/1.6 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; }
  .skr { gap: 8px; }
  .skr i { display: block; height: 9px; max-width: 100%; background: var(--fill-strong); animation: sk-pulse 1500ms ease-in-out infinite; }
  :global(html[data-motion="reduce"]) .lr { transition: none; }
  :global(html[data-motion="reduce"]) .skr i { animation: none; }
  @media (max-width: 700px) {
    .lr { min-height: 56px; }
    .lr.one { min-height: 40px; }
  }
</style>
