<script>
  import Segm from "./Segm.svelte";
  let { n, sub = "", p = null, v = "", v2 = null, cls = "", dot = "" } = $props();
</script>

<div class="lrow {cls}">
  <span class="n">{#if dot}<i class="dot {dot}" style="margin-right:8px"></i>{/if}{n}{#if sub}<i>{sub}</i>{/if}</span>
  {#if p != null}<Segm v={p} {cls} />{/if}
  <span class="v">{v}</span>
  {#if v2 != null}<span class="v2">{v2}</span>{/if}
</div>
