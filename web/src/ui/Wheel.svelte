<script>
  import { haptic } from "../lib/shell.js";
  let { items, index = 0, id = "", onpick, fine = false } = $props();
  let el;
  let wheel = null;
  let made = null;
  $effect(() => {
    const list = items;
    const at = index;
    if (wheel && made === list) {
      if (wheel.index !== at) wheel.set(at);
      return;
    }
    made = list;
    wheel = window.OrbitWheel(el, list, at, it => onpick && onpick(it), fine, () => haptic("tick"));
  });
</script>

<div bind:this={el} {id}></div>
