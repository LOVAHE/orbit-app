<script>
  import { untrack } from "svelte";
  import Tags from "./Tags.svelte";
  import LogRows from "./LogRows.svelte";
  import { api } from "../lib/util.js";
  import { errText, fmt, t } from "../lib/i18n.svelte.js";
  import { paceOf } from "../lib/view.svelte.js";
  import { followLines } from "../lib/follow.js";
  import { groupOf } from "../lib/group.js";

  let { server, query = "", fixed = "", limited = $bindable(""), onfix = null, id = "jcard" } = $props();
  const I = $derived(fmt());
  const RANGES = ["15m", "1h", "today", "boot"];
  const RLABEL = { "15m": "lg.r15m", "1h": "lg.r1h", today: "lg.rtoday", boot: "lg.rboot" };
  const MAXROWS = 5000;
  const TOP = 5;
  let range = $state(untrack(() => (fixed ? "boot" : "1h")));
  let level = $state("");
  let picked = $state("");
  let follow = $state(false);
  let wide = $state(false);
  let lines = $state([]);
  let pages = $state(0);
  let next = $state(null);
  let counts = $state(null);
  let kind = $state("");
  let error = $state("");
  let failed = $state("");
  let loading = $state(true);
  let more = $state(false);
  let gen = 0;
  const source = $derived(fixed || picked);
  const text = $derived(kind === "text");
  const group = $derived(groupOf(limited));
  const keyOf = l => l.cursor || `${l.ts}|${l.source}|${l.text}`;
  const nameOf = k => k.slice(2).replace(/\.service$/, "");

  const levels = $derived(text ? [] : [["e", "lg.e", "error"], ["w", "lg.w", "warning"], ["i", "lg.i", "info"]].map(([k, label, m]) => ({ k, label: t(label), m, n: (counts && (counts.levels.find(c => c.k === k) || {}).n) || null })));
  const srcAll = $derived(fixed || !counts ? [] : counts.sources);
  const sources = $derived.by(() => {
    if (srcAll.length <= TOP + 1 || wide || (picked && srcAll.findIndex(c => c.k === picked) >= TOP)) return srcAll.map(c => ({ k: c.k, label: nameOf(c.k), n: c.n }));
    const rest = srcAll.slice(TOP);
    return [...srcAll.slice(0, TOP).map(c => ({ k: c.k, label: nameOf(c.k), n: c.n })), { k: "*", label: t("lg.others", { n: I.num(rest.length) }), n: rest.reduce((a, c) => a + c.n, 0) }];
  });
  const total = $derived(counts ? `${I.num(counts.matched)}${counts.capped ? "+" : ""}` : "");
  const head = $derived(follow ? t("lg.live") : [text ? t("lg.latest") : t(RLABEL[range]), counts ? t("lg.n", { n: total }) : ""].filter(Boolean).join(" · "));

  const ask = extra => api("/journal", { id: server.id, range: text ? "" : range, level: text ? "" : level, source, ...extra });

  async function first() {
    const my = ++gen;
    try {
      const r = await ask({ counts: true });
      if (my !== gen) return;
      kind = r.kind || kind;
      limited = r.limited || "";
      failed = r.error || "";
      counts = r.counts || null;
      if (pages > 1) {
        const top = lines.length ? lines[0].ts : 0;
        const have = new Set(lines.map(keyOf));
        lines = [...r.lines.filter(l => l.ts >= top && !have.has(keyOf(l))), ...lines].slice(0, MAXROWS);
      } else {
        lines = r.lines;
        next = r.next || null;
        pages = 1;
      }
      error = "";
    } catch (e) {
      if (my === gen) error = errText(e.message, server);
    }
    if (my === gen) loading = false;
  }

  async function earlier() {
    if (!next || more) return;
    more = true;
    const my = gen;
    try {
      const r = await ask({ cursor: next });
      if (my === gen) {
        const have = new Set(lines.map(keyOf));
        lines = [...lines, ...r.lines.filter(l => !have.has(keyOf(l)))].slice(0, MAXROWS);
        next = lines.length < MAXROWS ? r.next || null : null;
        pages++;
      }
    } catch (e) {
      if (my === gen) error = errText(e.message, server);
    }
    more = false;
  }

  function add(fresh) {
    const have = new Set(lines.map(keyOf));
    lines = [...fresh.filter(l => !have.has(keyOf(l))).reverse(), ...lines].slice(0, MAXROWS);
  }

  function follower(lvl, src) {
    const ctl = new AbortController();
    (async () => {
      await first();
      while (!ctl.signal.aborted) {
        let end = "";
        try {
          await followLines("/logs/follow", { id: server.id, level: lvl, source: src }, ctl.signal, m => {
            if (m.lines && m.lines.length) add(m.lines);
            if (m.end) end = m.end;
          });
        } catch (e) {
          if (ctl.signal.aborted) return;
          error = errText(e.message, server);
        }
        if (ctl.signal.aborted) return;
        if (end !== "time") {
          follow = false;
          return;
        }
      }
    })();
    return () => ctl.abort();
  }

  $effect(() => {
    range;
    level;
    source;
    untrack(() => {
      gen++;
      pages = 0;
      next = null;
      lines = [];
      loading = true;
      wide = false;
    });
  });

  $effect(() => {
    level;
    source;
    range;
    if (follow) return untrack(() => follower(text ? "" : level, source));
    untrack(first);
    const tick = setInterval(() => !document.hidden && first(), untrack(() => paceOf(server.id, "logs")));
    return () => clearInterval(tick);
  });

  const pickLevel = k => (level = level === k ? "" : k);
  const pickSource = k => {
    if (k === "*") wide = true;
    else picked = picked === k ? "" : k;
  };
</script>

<div class="jc" {id}>
  <div class="card-h"><h3>{t("s.logs")}</h3><span class="m" id="jsum">{head}</span></div>
  {#if fixed && limited}
    <div class="mhead jlim"><span>{group ? t("a.group", { g: group }) : t("lg.limited")}{#if group && onfix}<button type="button" class="btn btn-line btn-sm jfix" data-fix={group} onclick={() => onfix(group)}>{t("lg.grant")}</button>{/if}</span></div>
  {/if}
  <div class="jbar">
    {#if !text}<nav class="seg" id="jrange" class:off={follow}>{#each RANGES as k}<button type="button" data-k={k} class:on={range === k} disabled={follow} onclick={() => (range = k)}>{t(RLABEL[k])}</button>{/each}</nav>{/if}
    <span class="jfollow"><span>{t("lg.follow")}</span><button type="button" id="jfollow" class="tg" class:on={follow} role="switch" aria-checked={follow} aria-label={t("lg.follow")} onclick={() => (follow = !follow)}><i></i></button></span>
  </div>
  {#if levels.length}<Tags id="jlevel" tags={levels} on={level} onpick={pickLevel} />{/if}
  {#if sources.length}<Tags id="jsrc" tags={sources} on={picked} attr="src" onpick={pickSource} />{/if}
  {#if error}<p class="none err">{error}</p>{/if}
  {#if failed && !lines.length}
    <p class="none">{t("more.nologs")}</p>
  {:else}
    <LogRows id="jlist" {lines} {loading} {query} {keyOf} />
    {#if !loading && !lines.length && !error}<p class="none">{t("more.none")}</p>{/if}
  {/if}
  {#if next && !follow}<button type="button" class="btn btn-secondary btn-sm jmore" id="jmore" class:m-busy={more} disabled={more} onclick={earlier}>{t("lg.more")}</button>{/if}
</div>

<style>
  .jc > .card-h { padding-left: 8px; padding-right: 8px; }
  .jbar { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; margin: 2px 8px 12px; }
  .jbar .seg button:disabled { cursor: default; }
  .seg.off { opacity: .4; }
  .jfollow { display: inline-flex; align-items: center; gap: 10px; margin-left: auto; font-size: 13.5px; font-weight: 550; color: var(--ink-2); }
  .jc :global(.tagrow) { margin-bottom: 8px; }
  .jmore { margin: 10px 8px 0; }
  .err { color: var(--down); }
  .jlim { margin-top: 4px; }
  .jfix { margin-left: 12px; }
  @media (max-width: 700px) {
    .jbar .seg { display: flex; width: 100%; min-width: 0; }
    .jbar .seg button { flex: 1 1 auto; min-width: 0; min-height: 36px; padding-left: 6px; padding-right: 6px; overflow: hidden; text-overflow: ellipsis; }
  }
</style>
