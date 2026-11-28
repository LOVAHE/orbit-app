<script>
  let { v = 0, cls = "" } = $props();
  const k = $derived(Math.round(Math.max(0, Math.min(100, v)) / 10));
</script>

<span class="segm {cls}">{#each Array(10) as _, i}<i class:on={i < k}></i>{/each}</span>
