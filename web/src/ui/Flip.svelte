<script>
  import { app } from "../lib/store.svelte.js";
  import { rise } from "./motion.js";
  let { id, cls = "", delay = 0, front, rear } = $props();
  const on = $derived(!!app.flipped[id]);

  function toggle(e) {
    if (e.target.closest("a, button, tr.grp, .tag, input")) return;
    app.flipped[id] = !on;
  }

  function key(e) {
    if (e.key !== "Enter" && e.key !== " ") return;
    e.preventDefault();
    app.flipped[id] = !on;
  }
</script>

<div class="flip {cls}" class:on role="button" tabindex="0" aria-pressed={on} data-id={id} onclick={toggle} onkeydown={key} in:rise={{ delay }}>
  <div class="flip-in">{@render front()}{@render rear()}</div>
</div>
