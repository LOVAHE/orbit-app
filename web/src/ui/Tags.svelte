<script>
  import { fmt } from "../lib/i18n.svelte.js";
  import { MANY, toneOf } from "../lib/tones.js";

  let { id = "", tags = [], on = null, onpick, attr = "tag", label = undefined, cls = "", nid = undefined } = $props();
  const I = $derived(fmt());
  const isOn = k => (typeof on === "function" ? on(k) : on != null && on === k);
  const tones = $derived(tags.map(g => toneOf(g.m)));
  const colored = $derived(tags.length <= MANY && tones.every(Boolean));
  const sum = $derived(tags.reduce((a, g) => a + (g.n || 0), 0));
  const any = $derived(tags.some(g => isOn(g.k)));
</script>

<div class="tagrow {cls}" class:picked={any} class:colored>
  <div class="tbar" class:empty={!sum} class:dense={tags.length > 24} aria-hidden="true">{#if sum}{#each tags as g, i (g.k)}<button type="button" tabindex="-1" aria-label={g.label} data-seg={g.k} class:on={isOn(g.k)} style:flex-grow={g.n || 0} style:--tc={colored ? tones[i] : "var(--ink-3)"} onclick={() => onpick(g.k)}></button>{/each}{/if}</div>
  <nav class="tags gtags" class:many={tags.length > 4} style:--tn={tags.length} data-for={id || undefined} id={nid} aria-label={label}>{#each tags as g, i (g.k)}<button type="button" {...{ ["data-" + attr]: g.k }} class:on={isOn(g.k)} aria-pressed={isOn(g.k)} style:--tc={colored ? tones[i] : null} onclick={() => onpick(g.k)}>{#if colored}<span class="td"></span>{/if}<span class="tl">{g.label}</span>{#if g.n != null}<i>{I.num(g.n)}</i>{/if}</button>{/each}</nav>
</div>
