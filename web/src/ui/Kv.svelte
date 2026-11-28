<script>
  let { pairs = [] } = $props();
</script>

<div class="dkv">{#each pairs.filter(Boolean) as [k, v]}<span><i>{k}</i>{v}</span>{/each}</div>
