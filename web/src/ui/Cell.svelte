<script>
  import Flip from "./Flip.svelte";
  import Icon from "./Icon.svelte";
  import { t } from "../lib/i18n.svelte.js";
  import { rise } from "./motion.js";
  let { id, span = "", n = "", title, meta = "", tag = "", metaCls = "", rearTitle = "", rearMeta = "", rear = null, onmore = null, children } = $props();
  const delay = $derived(20 + Number(n) * 22);
</script>

{#snippet head(h, m, cls, chip)}
  <div class="dh"><span class="ix">{n}</span><h3>{h}</h3><span class="m {cls}">{m}{#if chip}{m ? " · " : ""}<span class="tag xs">{chip}</span>{/if}</span>{#if onmore}<button type="button" class="xp" aria-label={t("more.open")} onclick={onmore}><Icon name="expand" size={12} sw={2} /></button>{/if}</div>
{/snippet}

{#if rear}
  <Flip {id} cls={span} {delay}>
    {#snippet front()}
      <section class="dcell" {id}>{@render head(title, meta, metaCls, tag)}{@render children()}</section>
    {/snippet}
    {#snippet rear()}
      <section class="dcell back">{@render head(rearTitle, rearMeta, "", "")}{@render rearBody()}</section>
    {/snippet}
  </Flip>
{:else}
  <section class="dcell {span}" {id} in:rise={{ delay }}>{@render head(title, meta, metaCls, tag)}{@render children()}</section>
{/if}

{#snippet rearBody()}{@render rear()}{/snippet}
