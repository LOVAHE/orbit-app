<script module>
  const owned = $state({});
  export const holding = $state({});
</script>

<script>
  import { untrack } from "svelte";
  import { api } from "../lib/util.js";
  import { t } from "../lib/i18n.svelte.js";

  let { res, server, ondone = null, last = false } = $props();
  const first = untrack(() => res);
  const at = Date.now() + (first.undo_in || 0) * 1000;
  const seen = Date.now() + (first.at_in || 0) * 1000;
  let now = $state(Date.now());
  let cur = $state(first);
  const phase = $derived(cur.trial === "cut" && cur.wait ? (now < at ? "wait" : "check") : cur.wait && now >= at ? "check" : cur.trial);
  const hidden = $derived(last && !!owned[first.tid]);
  const clock = ms => new Date(ms).toLocaleTimeString(document.documentElement.lang, { hour: "2-digit", minute: "2-digit", second: "2-digit" });
  const pause = ms => new Promise(r => setTimeout(r, Math.max(0, ms)));

  $effect(() => {
    if (!last && server && first.held_in > 0) untrack(() => (holding[server.id] = Math.max(holding[server.id] || 0, Date.now() + first.held_in * 1000)));
  });

  $effect(() => {
    if (last || first.signin === false || !first.tid) return;
    const tid = first.tid;
    untrack(() => (owned[tid] = true));
    return () => untrack(() => cur.wait && delete owned[tid]);
  });

  $effect(() => {
    if (hidden) return;
    let stop = false;
    const tick = setInterval(() => (now = Date.now()), 1000);
    (async () => {
      if (first.wait) {
        await pause(at - Date.now() + 5000);
        for (let i = 0; i < 40 && !stop; i++) {
          let r = {};
          try {
            r = await api("/act/try", { id: server.id });
          } catch (e) {}
          if (stop) return;
          if (!r.trial || !r.wait) {
            cur = r.trial ? r : { ...cur, wait: false, trial: "gone" };
            break;
          }
          await pause(3000);
        }
      } else if (last) {
        await api("/act/try", { id: server.id }).catch(() => {});
      }
      clearInterval(tick);
      if (!stop && !last && ondone && first.wait) ondone(first);
    })();
    return () => {
      stop = true;
      clearInterval(tick);
    };
  });
</script>

{#if !hidden && phase !== "gone" && (last || phase !== "kept")}
  {#if last}<code class="tcmd">{cur.command}</code>{/if}
  <div class="atry {phase}" data-try={phase}>
    {#if phase === "wait"}{t("fw.cut", { n: Math.max(0, Math.ceil((at - now) / 1000)) })}{:else if phase === "check"}{t("fw.check")}{:else if phase === "back"}{last ? t("fw.undone", { t: clock(at) }) : t("fw.back")}{:else if phase === "lost"}{t("fw.lost", { t: clock(at) })}{:else if phase === "kept"}{t("fw.kept", { t: clock(seen) })}{:else}{t("fw.maybe", { t: clock(at) })}{/if}
  </div>
{/if}
{#if !hidden && cur.signin === false}<div class="anote" data-try="signin">{t("fw.stale")}</div>{/if}

<style>
  .atry { margin-top: 6px; font-weight: 600; font-variant-numeric: tabular-nums; overflow-wrap: anywhere; }
  .atry.wait, .atry.lost { color: var(--down); }
  .atry.check { color: var(--ink-2); }
  .atry.back, .atry.kept { color: var(--ok); }
  .atry.unsure { color: var(--warn); }
  .tcmd { display: block; margin-top: 6px; font: 400 12px/1.5 var(--font-mono); color: var(--ink-2); font-weight: 400; overflow-wrap: anywhere; }
  .anote { margin-top: 4px; color: var(--ink-2); font-size: var(--text-label); }
</style>
