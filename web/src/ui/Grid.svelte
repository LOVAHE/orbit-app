<script>
  import Segm from "./Segm.svelte";
  import Tags from "./Tags.svelte";
  import Icon from "./Icon.svelte";
  import AlertRule from "./AlertRule.svelte";
  import { ruleOf } from "../lib/alerts.svelte.js";
  import { t } from "../lib/i18n.svelte.js";

  let { id = "", cols, rows, rowKey, sort = $bindable(null), query = "", text = null, detail = null, limit = 200, tag = null, loading = false, alert = null } = $props();
  let editing = $state(null);
  const usualOf = r => (alert.usual ? alert.usual(r) : true);
  const span = $derived(shown.length + (alert ? 1 : 0));
  const WIDTHS = [62, 44, 78, 52, 70, 38, 58, 66];
  let open = $state(null);
  let picked = $state(null);
  const tags = $derived.by(() => {
    if (!tag) return [];
    const seen = new Map();
    for (const r of rows) {
      const g = tag(r);
      if (!g) continue;
      const cur = seen.get(g.k);
      if (cur) cur.n++;
      else seen.set(g.k, { ...g, n: 1 });
    }
    return [...seen.values()];
  });
  const inTag = $derived(picked != null && tags.some(g => g.k === picked) ? rows.filter(r => (tag(r) || {}).k === picked) : rows);
  let all = $state(false);
  const mobile = matchMedia("(max-width: 700px)").matches;
  const shown = $derived(mobile ? cols.filter(c => c.m).sort((a, b) => a.m - b.m) : cols);
  const chip = $derived(!!tag && !shown.some(c => c.tagcol));
  const q = $derived(query.trim().toLowerCase());
  const filtered = $derived(q && text ? inTag.filter(r => text(r).toLowerCase().includes(q)) : inTag);
  const late = r => (r.ghost ? 0 : 1);
  const sorted = $derived.by(() => {
    const c = sort && cols.find(k => k.k === sort.k);
    if (!c) return filtered;
    const val = c.val || c.text;
    return [...filtered].sort((a, b) => {
      const x = val(a);
      const y = val(b);
      return late(a) - late(b) || (typeof x === "number" && typeof y === "number" ? x - y : String(x).localeCompare(String(y), undefined, { numeric: true })) * sort.dir;
    });
  });
  const visible = $derived.by(() => {
    const seen = new Map();
    return (all ? sorted : sorted.slice(0, limit)).map(r => {
      const k = rowKey(r);
      const n = seen.get(k) || 0;
      seen.set(k, n + 1);
      return { r, k: n ? `${k}\u0001${n}` : k };
    });
  });

  function by(c) {
    sort = sort && sort.k === c.k ? { k: c.k, dir: -sort.dir } : { k: c.k, dir: c.r ? -1 : 1 };
  }

  function pick(r, k) {
    if (!detail || r.ghost) return;
    if (getSelection().toString()) return;
    open = open === k ? null : k;
  }
</script>

{#if tags.length > 1}
  <Tags {id} {tags} on={picked} onpick={k => (picked = picked === k ? null : k)} />
{/if}
<table class="dt gt" {id}>
  <thead>
    <tr>
      {#each shown as c (c.k)}
        <th class:r={c.r} class:on={sort && sort.k === c.k} style:width={(mobile ? c.mw : c.w) ? (mobile ? c.mw : c.w) + "px" : null} data-k={c.k} onclick={() => by(c)}>{c.label}{#if sort && sort.k === c.k}<span class="sd">{sort.dir < 0 ? "↓" : "↑"}</span>{/if}</th>
      {/each}
      {#if alert}<th class="bl"></th>{/if}
    </tr>
  </thead>
  <tbody>
    {#if loading && !rows.length}
      {#each WIDTHS as w, i}
        <tr class="gr skr" class:sktall={chip}>{#each shown as c, j (c.k)}<td class:r={c.r}><i style="width:{c.r ? 34 + ((i + j) % 3) * 8 : WIDTHS[(i + j * 3) % 8]}%"></i></td>{/each}{#if alert}<td class="bl"></td>{/if}</tr>
      {/each}
    {/if}
    {#each visible as { r, k } (k)}
      <tr class="gr" class:pick={!!detail && !r.ghost} class:ghost={r.ghost} class:open={open === k} onclick={() => pick(r, k)}>
        {#each shown as c (c.k)}
          <td class:r={c.r} class:dim={c.dim} class:warn={c.warn && !!c.warn(r) && c.warn(r) !== "down"} class:down={c.warn && c.warn(r) === "down"}>
            {#if c.dot}<i class="dot {c.dot(r)}"></i>{/if}{#if c.bar}<Segm v={c.bar(r)} cls={c.warn && c.warn(r) ? "warn" : ""} />{:else}{c.text(r)}{#if c.sub && c.sub(r)}<span class="sub">{c.sub(r)}</span>{/if}{#if chip && c === shown[0] && tag(r)}<span class="l2"><span class="tag xs {tag(r).cls || ''}">{tag(r).label}</span></span>{/if}{/if}
          </td>
        {/each}
        {#if alert}
          {@const on = ruleOf(alert.server, alert.kind, alert.item(r), usualOf(r)).on}
          <td class="bl"><button type="button" class="bell" class:on class:open={editing === k} aria-label={t("t.alerts")} aria-pressed={on} onclick={e => { e.stopPropagation(); editing = editing === k ? null : k; }}><Icon name="bell" size={15} /></button></td>
        {/if}
      </tr>
      {#if alert && editing === k}
        <tr class="und"><td colspan={span}><AlertRule server={alert.server} rule={alert.kind} item={alert.item(r)} usual={usualOf(r)} /></td></tr>
      {/if}
      {#if detail && open === k}
        <tr class="det"><td colspan={span}>{@render detail(r)}</td></tr>
      {/if}
    {/each}
  </tbody>
</table>
{#if !visible.length && !(loading && !rows.length)}<p class="none">{t("more.none")}</p>{/if}
{#if sorted.length > visible.length}<button type="button" class="btn btn-secondary btn-sm allbtn" onclick={() => (all = true)}>{t("more.all", { n: sorted.length })}</button>{/if}

<style>
  .gt th { cursor: pointer; user-select: none; padding-bottom: 8px; }
  .gt th.on { color: var(--ink); }
  .sd { margin-left: 4px; }
  .gr.pick { cursor: pointer; }
  .gr.open td { background: var(--fill); }
  .gr td:first-child, .gt th:first-child { padding-left: 8px; }
  .gr td:last-child, .gt th:last-child { padding-right: 8px; }
  .gr td.warn { color: var(--warn); font-weight: 600; }
  .gr td.down { color: var(--down); font-weight: 600; }
  .sub { color: var(--ink-3); margin-left: 8px; }
  .l2 { display: block; margin-top: 3px; line-height: 1; }
  .l2 .warn { color: var(--warn); }
  .l2 .down { color: var(--down); }
  .gr:has(.l2) td, .skr.sktall td { height: 52px; }
  .bl { width: 38px; padding: 0 4px 0 0 !important; text-align: right; }
  .bell { width: 30px; height: 26px; display: inline-grid; place-items: center; color: var(--ink-3); opacity: .55; cursor: pointer; transition: color var(--dur-fast) var(--ease), opacity var(--dur-fast) var(--ease), background var(--dur-fast) var(--ease); }
  .bell.on { color: var(--accent); opacity: 1; }
  .bell.open { background: var(--fill-strong); opacity: 1; }
  .det td { height: auto; white-space: normal; overflow: visible; padding: 10px 8px 14px; background: var(--fill); user-select: text; -webkit-user-select: text; }
  .und td { height: auto; overflow: visible; padding: 0 8px 8px; background: var(--fill); }
  .allbtn { margin: 10px 8px 0; }
  @media (max-width: 700px) {
    .gr td { height: 40px; }
    .gr:has(.l2) td, .skr.sktall td { height: 56px; }
    .bell { width: 36px; height: 36px; }
    .bl { width: 42px; }
    .sub { display: none; }
  }
</style>
