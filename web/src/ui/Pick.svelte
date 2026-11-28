<script module>
  let seq = 0;
  const drawnMode = () => document.documentElement.dataset.pick === "drawn";
</script>

<script>
  import { tick, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import { onScreen, placeAt } from "../lib/anchor.js";

  let { value = $bindable(), options = [], id = undefined, cls = "", label = "", disabled = false, bare = false, onchange = undefined } = $props();

  const drawn = drawnMode();
  const lid = untrack(() => (id || "pick-" + ++seq) + "-list");
  let open = $state(false);
  let active = $state(-1);
  let up = $state(false);
  let btn = $state(null);
  let list = $state(null);
  let typed = "";
  let typedAt = 0;

  const at = $derived(options.findIndex(o => o.value === value));
  const shown = $derived(at >= 0 ? options[at].label : "");
  const dataOf = o => Object.fromEntries(Object.entries(o.data || {}).map(([k, v]) => ["data-" + k, v]));

  function nativeChange() {
    if (onchange) onchange(value);
  }

  function portal(node) {
    document.body.appendChild(node);
    return { destroy: () => node.remove() };
  }

  const anchorEl = () => (btn.parentElement && btn.parentElement.tagName === "LABEL" ? btn.parentElement : btn);

  function place() {
    if (!open || !btn || !list) return;
    if (!onScreen(btn)) return shut(false);
    const a = anchorEl();
    list.style.minWidth = a.getBoundingClientRect().width + "px";
    list.style.maxHeight = "";
    const p = placeAt(list, a, { align: "start", up: true, minWidth: a.getBoundingClientRect().width });
    up = p.up;
    list.style.left = p.x + "px";
    list.style.top = p.y + "px";
    list.style.maxHeight = p.h + "px";
  }

  let frame = 0;
  const soon = e => {
    if (list && e && e.target && e.target.nodeType === 1 && list.contains(e.target)) return;
    if (!frame) frame = requestAnimationFrame(() => { frame = 0; place(); });
  };
  const outside = e => {
    if (btn && anchorEl().contains(e.target)) return;
    if (list && list.contains(e.target)) return;
    shut(false);
  };

  function show(to) {
    if (disabled || open || !options.length) return;
    active = to != null ? to : Math.max(0, at);
    open = true;
    addEventListener("scroll", soon, true);
    addEventListener("resize", soon);
    addEventListener("pointerdown", outside, true);
    tick().then(() => {
      place();
      reveal();
    });
  }

  function shut(refocus) {
    if (!open) return;
    open = false;
    removeEventListener("scroll", soon, true);
    removeEventListener("resize", soon);
    removeEventListener("pointerdown", outside, true);
    if (frame) cancelAnimationFrame(frame);
    frame = 0;
    if (refocus && btn) btn.focus({ preventScroll: true });
  }

  function choose(i) {
    const o = options[i];
    shut(true);
    if (!o || o.value === value) return;
    value = o.value;
    if (onchange) onchange(o.value);
  }

  function reveal() {
    if (!list || active < 0) return;
    const el = list.children[active];
    if (el) el.scrollIntoView({ block: "nearest" });
  }

  function move(i) {
    active = Math.max(0, Math.min(options.length - 1, i));
    tick().then(reveal);
  }

  function seek(ch) {
    const now = performance.now();
    typed = now - typedAt < 700 ? typed + ch : ch;
    typedAt = now;
    const n = options.length;
    const from = typed.length > 1 ? Math.max(0, active) : active + 1;
    for (let k = 0; k < n; k++) {
      const i = (from + k) % n;
      if (String(options[i].label).toLowerCase().startsWith(typed)) return i;
    }
    return -1;
  }

  function key(e) {
    if (disabled) return;
    const k = e.key;
    if (!open) {
      if (k === "ArrowDown" || k === "ArrowUp" || k === "Enter" || k === " ") {
        e.preventDefault();
        show();
      } else if (k === "Home" || k === "End") {
        e.preventDefault();
        show(k === "Home" ? 0 : options.length - 1);
      } else if (k.length === 1 && /\S/.test(k) && !e.ctrlKey && !e.metaKey && !e.altKey) {
        const i = seek(k.toLowerCase());
        if (i >= 0) show(i);
      }
      return;
    }
    if (k === "ArrowDown") move(active + 1);
    else if (k === "ArrowUp") move(active - 1);
    else if (k === "Home") move(0);
    else if (k === "End") move(options.length - 1);
    else if (k === "PageDown") move(active + 8);
    else if (k === "PageUp") move(active - 8);
    else if (k === "Enter" || k === " ") choose(active);
    else if (k === "Escape") {
      e.stopPropagation();
      shut(true);
    } else if (k === "Tab") {
      shut(false);
      return;
    } else if (k.length === 1 && /\S/.test(k) && !e.ctrlKey && !e.metaKey && !e.altKey) {
      const i = seek(k.toLowerCase());
      if (i >= 0) move(i);
      return;
    } else return;
    e.preventDefault();
  }

  $effect(() => {
    if (disabled && open) shut(false);
  });
  $effect(() => () => shut(false));
</script>

{#if drawn}
  <button type="button" bind:this={btn} class="pick {cls}" class:bare {id} role="combobox" aria-label={label} aria-haspopup="listbox" aria-expanded={open} aria-controls={lid} aria-activedescendant={open && active >= 0 ? lid + "-" + active : undefined} {disabled} value={value == null ? "" : String(value)} onclick={() => (open ? shut(true) : show())} onkeydown={key}>{#if !bare}<span class="pv">{shown}</span><Icon name="chevron" size={11} />{/if}</button>
  <div class="droplist" class:up id={lid} role="listbox" aria-label={label} hidden={!open} bind:this={list} use:portal>
    {#each options as o, i}
      <!-- svelte-ignore a11y_click_events_have_key_events -->
      <div role="option" id={lid + "-" + i} class:on={o.value === value} class:act={i === active} aria-selected={o.value === value} data-value={String(o.value)} {...dataOf(o)} onpointerdown={e => e.preventDefault()} onpointermove={() => (active = i)} onclick={() => choose(i)}>{o.label}</div>
    {/each}
  </div>
{:else}
  <select class="pick {cls}" {id} aria-label={label} bind:value {disabled} onchange={nativeChange}>
    {#each options as o}<option value={o.value} class:on={!!o.on} {...dataOf(o)}>{o.label}</option>{/each}
  </select>
{/if}

<style>
  button.pick { display: inline-flex; align-items: center; gap: 6px; min-width: 0; max-width: 100%; height: 100%; padding: 0; border: 0; background: none; font: inherit; color: inherit; text-align: left; cursor: pointer; }
  button.pick:disabled { cursor: default; }
  button.pick:focus-visible { outline: none; }
  .pv { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  button.pick :global(svg) { flex: none; transform: rotate(90deg); color: var(--ink-3); }
  .droplist { position: fixed; z-index: 60; left: 0; top: 0; max-width: min(360px, calc(100vw - 16px)); padding: 4px; background: var(--surface); box-shadow: var(--shadow); overflow-y: auto; overscroll-behavior: contain; opacity: 1; transform: none; transition: opacity var(--dur-fast) var(--ease), transform var(--dur-fast) var(--ease); }
  .droplist[hidden] { display: none; }
  @starting-style { .droplist:not([hidden]) { opacity: 0; transform: translateY(-4px); } .droplist.up:not([hidden]) { transform: translateY(4px); } }
  :global(html[data-motion="reduce"]) .droplist { transition: none; }
  .droplist [role="option"] { display: flex; align-items: center; min-height: 34px; padding: 0 10px; font: 400 12.5px var(--font-ui); color: var(--ink-2); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; cursor: pointer; user-select: none; -webkit-user-select: none; }
  .droplist [role="option"].act { background: var(--fill); color: var(--ink); }
  .droplist [role="option"].on { color: var(--ink); font-weight: 600; box-shadow: inset 2px 0 0 var(--accent); }
  @media (max-width: 700px), (pointer: coarse) { .droplist [role="option"] { min-height: 44px; font-size: 14px; } }
</style>
