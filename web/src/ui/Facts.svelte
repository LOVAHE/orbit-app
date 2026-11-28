<script>
  let { pairs } = $props();
</script>

<dl class="fx">
  {#each pairs.filter(p => p && p[1] != null && p[1] !== "") as [k, v]}<div><dt>{k}</dt><dd>{v}</dd></div>{/each}
</dl>

<style>
  .fx { display: grid; grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 8px 18px; margin: 0; }
  .fx div { min-width: 0; }
  .fx dt { font-size: var(--text-label); color: var(--ink-3); }
  .fx dd { margin: 1px 0 0; font-size: var(--text-data); overflow-wrap: anywhere; }
  @media (max-width: 700px) {
    .fx { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
  }
</style>
