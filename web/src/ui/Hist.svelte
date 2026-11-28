<script>
  let { vals = [] } = $props();
  const bars = $derived((vals || []).slice(-40));
</script>

<svg class="hist" viewBox="0 0 400 100" preserveAspectRatio="none">
  {#each bars as v, i}
    <rect x={(40 - bars.length + i) * 10 + 1} y={(100 - v).toFixed(1)} width="8" height={Math.max(0, v).toFixed(1)} class:now={i === bars.length - 1} />
  {/each}
</svg>
