<script>
  let { shape } = $props();
</script>

<div class="skel" style="height:{shape.h}px">{#each shape.b as b}<i class="sk-{b[0]}" style="left:{b[1]}px;top:{b[2]}px;width:{b[3]}px;height:{b[4]}px"></i>{/each}</div>
