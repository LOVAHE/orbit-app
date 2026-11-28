<script>
  import { tick } from "svelte";
  import Icon from "../Icon.svelte";
  import Tags from "../Tags.svelte";
  import { fmt, t } from "../../lib/i18n.svelte.js";
  import { unfold } from "../motion.js";

  let { rules, chains = [], zoned = false, query = "", detail } = $props();
  const I = $derived(fmt());
  const VERDICTS = ["allow", "deny", "reject", "limit"];
  const TARGETS = { jump: "fw.a.jump", goto: "fw.a.jump", return: "fw.a.return", dnat: "fw.a.dnat", snat: "fw.a.snat", masquerade: "fw.a.masq", redirect: "fw.a.redirect", log: "fw.a.log", counter: "fw.a.count" };
  const ICMP = { 0: "echo-reply", 3: "destination-unreachable", 8: "echo-request", 11: "time-exceeded" };
  const FOLD = 4;
  const PAGE = 120;
  const NAMES = { in: "fw.g.in", fwd: "fw.g.fwd", out: "fw.g.out", other: "fw.g.other" };

  let picked = $state(null);
  let opened = $state({});
  let row = $state(null);
  let full = $state({});

  const kindOf = r => (r.action ? r.action : r.target || "");
  const tagOf = r => (r.action ? { k: r.action, label: t("fw.a." + r.action) } : { k: r.target || "other", label: t(TARGETS[r.target] || "fw.a.other") });
  const addr = a => (a || "").replace(/\/(32|128)$/, "");
  const fam = f => (f === "v6" ? "IPv6" : f === "v4" ? "IPv4" : "");
  const icmpish = p => /^(icmp|ipv6-icmp|icmpv6)(,|$)/.test(p || "");
  const PROTO = p => (p === "ipv6-icmp" || p === "icmpv6" ? "ICMPv6" : (p || "").toUpperCase().replace(/,/g, ", "));
  const anyProto = p => !p || p === "any" || p === "all";
  const iin = r => r.iif || (r.iface && r.dir !== "out" && !r.oif ? r.iface : "");
  const iout = r => r.oif || (r.iface && r.dir === "out" && !r.iif ? r.iface : "");
  const stateText = s => (/established/.test(s) ? t("fw.m.est") : s === "invalid" ? t("fw.m.invalid") : t("fw.m.state", { s }));
  const icmpText = r => `${PROTO(r.proto || "icmp")}${r.icmp ? " " + (ICMP[r.icmp] || r.icmp) : ""}`;
  const loop = r => iin(r) === "lo" && !iout(r);
  const ifText = r => {
    const a = iin(r);
    const b = iout(r);
    if (a && b) return `${a} → ${b}`;
    return a ? t("fw.m.in", { i: a }) : t("fw.m.out", { i: b });
  };

  function main(r) {
    if (r.raw) return { t: r.raw, mono: true, k: "raw" };
    if (r.port) return { t: anyProto(r.proto) ? r.port : `${r.port} ${PROTO(r.proto)}`, k: "port" };
    if (r.state) return { t: stateText(r.state), k: "state" };
    if (r.set) return { t: t("fw.m.set", { v: r.set }), k: "set" };
    if (loop(r)) return { t: t("fw.m.lo"), k: "lo" };
    if (r.source) return { t: addr(r.source), k: "src" };
    if (r.icmp || icmpish(r.proto)) return { t: icmpText(r), k: "icmp" };
    if (iin(r) || iout(r)) return { t: ifText(r), k: "if" };
    if (r.dest) return { t: t("fw.m.to", { v: addr(r.dest) }), k: "dst" };
    if (!anyProto(r.proto)) return { t: PROTO(r.proto), k: "proto" };
    if (r.to && (r.target === "jump" || r.target === "goto")) return { t: `→ ${r.to}`, k: "to" };
    return { t: t("fw.m.every"), k: "every" };
  }

  function quals(r, k, inet, flat) {
    const q = [];
    if (k === "raw") return r.comment ? [r.comment] : [];
    if (flat && (r.dir === "out" || r.dir === "fwd")) q.push(t("fw.d." + r.dir));
    if (k !== "state" && r.state) q.push(stateText(r.state));
    if (k !== "src" && r.source && !r.set) q.push(t("fw.m.from", { v: addr(r.source) }));
    if (k !== "dst" && r.dest) q.push(t("fw.m.to", { v: addr(r.dest) }));
    if (k !== "if" && k !== "lo" && (iin(r) || iout(r))) q.push(ifText(r));
    if (k !== "icmp" && r.icmp) q.push(icmpText(r));
    if (k !== "proto" && k !== "port" && k !== "icmp" && !anyProto(r.proto) && !icmpish(r.proto)) q.push(PROTO(r.proto));
    if (r.sport) q.push(t("fw.m.sport", { v: r.sport }));
    if (k !== "set" && r.set) q.push(t("fw.m.set", { v: r.set }));
    if (r.set && r.setn != null) q.push(t("fw.m.addrs", { n: I.num(r.setn) }));
    if (k !== "to" && r.to) q.push(`→ ${r.to}`);
    if (r.limit) q.push(`${t("fw.a.limit")} ${r.limit}`);
    if (inet && r.family) q.push(fam(r.family));
    if (r.comment) q.push(r.comment);
    return q;
  }

  const hay = r => [r.port, r.proto, r.source, r.dest, r.iface, r.iif, r.oif, r.comment, r.chain, r.state, r.set, r.to, r.target, r.raw, r.icmp].join(" ").toLowerCase();
  const tags = $derived.by(() => {
    const seen = new Map();
    for (const r of rules) {
      if (!VERDICTS.includes(r.action)) continue;
      const c = seen.get(r.action);
      if (c) c.n++;
      else seen.set(r.action, { k: r.action, label: t("fw.a." + r.action), n: 1, m: r.action });
    }
    return VERDICTS.map(k => seen.get(k)).filter(Boolean);
  });
  const chip = $derived(picked != null && tags.some(g => g.k === picked) ? picked : null);
  const q = $derived(query.trim().toLowerCase());
  const filtering = $derived(!!q || chip != null);
  const matched = $derived(rules.filter(r => (chip == null || r.action === chip) && (!q || hay(r).includes(q))));

  const keyOf = (r, i) => (r.n ? "n" + r.n : [r.chain, r.dir, r.action, r.proto, r.port, r.source, r.dest, r.iface, r.family, r.rich || "", i].join(":"));
  const runKey = r => [r.action, r.target, r.to, r.proto, r.port, r.sport, r.iif, r.oif, r.iface, r.dest, r.state, r.icmp, r.dir, r.limit].join("\u0001");
  const foldable = r => !!r.source && !r.set && !r.raw && !r.source.startsWith("@");

  function fold(list) {
    const out = [];
    let i = 0;
    while (i < list.length) {
      const r = list[i].r;
      let j = i + 1;
      if (foldable(r)) {
        const k = runKey(r);
        while (j < list.length && foldable(list[j].r) && runKey(list[j].r) === k) j++;
      }
      if (j - i >= FOLD) {
        out.push({ run: true, k: "run:" + list[i].k, items: list.slice(i, j) });
        i = j;
      } else {
        out.push(list[i]);
        i++;
      }
    }
    return out;
  }

  const groups = $derived.by(() => {
    const keyed = [];
    const dup = new Map();
    matched.forEach(r => {
      const base = keyOf(r, 0);
      const n = dup.get(base) || 0;
      dup.set(base, n + 1);
      keyed.push({ r, k: n ? `${base}\u0001${n}` : base });
    });
    const total = new Map();
    let out = [];
    if (chains.length) {
      for (const r of rules) total.set(r.at, (total.get(r.at) || 0) + 1);
      const by = new Map(chains.map(c => [c.at, []]));
      const stray = [];
      for (const x of keyed) (by.get(x.r.at) || stray).push(x);
      out = chains.map(c => ({ k: c.at, c, name: c.name, sub: `${c.family} ${c.table}`, dir: c.dir, pol: c.policy, inet: c.family === "inet", def: c.dir === "in", list: by.get(c.at), all: total.get(c.at) || 0 }));
      if (stray.length) out.push({ k: "\u0001", name: t("fw.g.other"), sub: "", dir: "other", pol: "", inet: true, def: false, list: stray, all: stray.length });
    } else if (zoned) {
      const by = new Map();
      for (const x of keyed) {
        if (!by.has(x.r.chain)) by.set(x.r.chain, []);
        by.get(x.r.chain).push(x);
      }
      out = [...by].map(([z, list]) => ({ k: "zone:" + z, name: z, sub: t("fw.c.zone"), dir: "in", pol: "", inet: true, def: true, list, all: list.length }));
    } else {
      out = [{ k: "all", name: "", sub: "", dir: "", pol: "", inet: true, def: true, list: keyed, all: keyed.length }];
    }
    return out.filter(g => !filtering || g.list.length).map(g => ({ ...g, items: fold(g.list) }));
  });
  const heads = $derived(chains.length > 0 || groups.length > 1);
  const isOpen = g => !heads || (q ? true : (opened[g.k] ?? g.def));

  function breakdown(list) {
    const seen = new Map();
    for (const { r } of list) {
      const g = tagOf(r);
      const c = seen.get(g.k);
      if (c) c.n++;
      else seen.set(g.k, { label: g.label, n: 1, v: VERDICTS.indexOf(g.k) });
    }
    return [...seen.values()].sort((a, b) => (a.v < 0 ? 9 : a.v) - (b.v < 0 ? 9 : b.v) || b.n - a.n).map(x => `${x.label} ${I.num(x.n)}`);
  }

  async function steady(el, change) {
    const top = el.getBoundingClientRect().top;
    change();
    await tick();
    const d = el.getBoundingClientRect().top - top;
    if (Math.abs(d) >= 1) window.scrollBy({ top: d, behavior: "instant" });
  }

  const flip = (g, el) => steady(el, () => (opened = { ...opened, [g.k]: !isOpen(g) }));
  const pick = (k, el) => {
    if (getSelection().toString()) return;
    steady(el, () => (row = row === k ? null : k));
  };
</script>

{#if tags.length > 1}
  <Tags id="fwgrid" {tags} on={chip} onpick={k => (picked = picked === k ? null : k)} />
{/if}

{#snippet line(r, k, inet, flat)}
  {@const m = main(r)}
  {@const qs = quals(r, m.k, inet, flat)}
  {@const g = tagOf(r)}
  <button type="button" class="gr" class:open={row === k} aria-expanded={row === k} data-kind={kindOf(r)} onclick={e => pick(k, e.currentTarget)}>
    <span class="tx"><span class="m" class:mono={m.mono} class:warn={r.public} data-m={m.k}>{m.t}</span>{#if qs.length}{" "}<span class="q">{qs.join(" · ")}</span>{/if}</span>{" "}
    <span class="tag xs" data-tag={g.k}>{g.label}</span>
  </button>
  {#if row === k}<div class="det" in:unfold>{@render detail(r)}</div>{/if}
{/snippet}

<div class="fwl" id="fwgrid">
  {#each groups as g (g.k)}
    {@const o = isOpen(g)}
    <section class="fg" class:open={o} class:heads data-at={g.k} data-dir={g.dir}>
      {#if heads}
        <button type="button" class="fgh" aria-expanded={o} disabled={!g.list.length} onclick={e => flip(g, e.currentTarget)}>
          <span class="gn"><Icon name="chevron" size={12} /><b>{g.name}</b><span class="gs">{g.sub}</span></span>
          <span class="gc">{I.num(filtering ? g.list.length : g.all)}</span>
          <span class="gm">{[g.dir && t(NAMES[g.dir]), g.pol && t("fw.pol", { a: t("fw.a." + g.pol) }), ...breakdown(g.list)].filter(Boolean).join(" · ")}</span>
        </button>
      {/if}
      {#if o && g.items.length}
        <ul class="fws">
          {#each g.items as it (it.k)}
            {#if it.run}
              {@const r0 = it.items[0].r}
              {@const m = main({ ...r0, source: "" })}
              {@const qs = quals({ ...r0, source: "" }, m.k, g.inet, !g.dir).filter(x => x !== fam(r0.family))}
              {@const tg = tagOf(r0)}
              {@const on = row === it.k}
              {@const lim = full[it.k] ? it.items.length : PAGE}
              <li class="fr" class:open={on}>
                <button type="button" class="gr run" class:open={on} aria-expanded={on} data-kind={kindOf(r0)} data-n={it.items.length} onclick={e => pick(it.items.some(x => row === x.k) ? row : it.k, e.currentTarget)}>
                  <span class="tx"><span class="m" data-m="run">{t("fw.m.addrs", { n: I.num(it.items.length) })}</span>{" "}<span class="q">{[m.k === "port" ? m.t : t("fw.m.allp"), ...(m.k === "port" || m.k === "every" ? [] : [m.t]), ...qs].join(" · ")}</span></span>
                  <span class="tag xs" data-tag={tg.k}>{tg.label}</span>
                </button>
                {#if on || it.items.some(x => row === x.k)}
                  <div class="adrs" in:unfold>
                    <div class="adl">
                      {#each it.items.slice(0, lim) as x (x.k)}
                        <button type="button" class="ad" class:on={row === x.k} title={x.r.comment || null} onclick={e => pick(x.k, e.currentTarget)}>{addr(x.r.source)}</button>
                      {/each}
                    </div>
                    {#if it.items.length > lim}<button type="button" class="btn btn-secondary btn-sm admore" onclick={() => (full = { ...full, [it.k]: true })}>{t("more.all", { n: I.num(it.items.length) })}</button>{/if}
                    {#each it.items as x (x.k)}{#if row === x.k}<div class="det">{@render detail(x.r)}</div>{/if}{/each}
                  </div>
                {/if}
              </li>
            {:else}
              <li class="fr" class:open={row === it.k}>{@render line(it.r, it.k, g.inet, !g.dir)}</li>
            {/if}
          {/each}
        </ul>
      {/if}
    </section>
  {/each}
</div>
{#if !matched.length && (filtering || !chains.length)}<p class="none">{t("more.none")}</p>{/if}

<style>
  .fwl { display: grid; gap: 2px; min-width: 0; }
  .fg { min-width: 0; }
  .fgh { width: 100%; display: grid; grid-template-columns: auto minmax(0, 1fr) auto; grid-template-areas: "n m c"; align-items: baseline; column-gap: 14px; row-gap: 2px; min-height: 36px; padding: 8px; text-align: left; cursor: pointer; font: 400 var(--text-data) var(--font-ui); color: var(--ink-2); min-width: 0; transition: background var(--dur-fast) var(--ease); }
  .fgh:disabled { cursor: default; }
  @media (hover: hover) {
    .fgh:not(:disabled):hover, .gr:hover { background: var(--fill); }
  }
  .gn { grid-area: n; display: flex; align-items: baseline; gap: 8px; min-width: 0; }
  .gn :global(svg) { flex: none; align-self: center; color: var(--ink-3); transition: transform var(--dur) var(--ease); }
  .fgh:disabled .gn :global(svg) { opacity: 0; }
  .fg.open > .fgh .gn :global(svg) { transform: rotate(90deg); }
  .gn b { font-weight: 600; color: var(--ink); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .gs { color: var(--ink-3); font-size: var(--text-label); white-space: nowrap; flex: none; }
  .gc { grid-area: c; color: var(--ink-2); font-variant-numeric: tabular-nums; }
  .gm { grid-area: m; min-width: 0; color: var(--ink-3); font-size: var(--text-label); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .fws { list-style: none; margin: 0 0 6px; padding: 0; animation: open-in var(--dur) var(--ease); }
  .heads .fws { padding-left: 20px; }
  @keyframes open-in { from { opacity: 0; transform: translateY(-4px); } to { opacity: 1; transform: none; } }
  .fr { min-width: 0; }
  .gr { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 34px; padding: 5px 8px; text-align: left; cursor: pointer; font: 400 var(--text-data) var(--font-ui); color: var(--ink); min-width: 0; transition: background var(--dur-fast) var(--ease); }
  .gr.open { background: var(--fill); }
  .tx { flex: 1; min-width: 0; display: flex; align-items: baseline; gap: 14px; white-space: nowrap; overflow: hidden; }
  .m { flex: 0 1 auto; min-width: 0; max-width: 70%; overflow: hidden; text-overflow: ellipsis; font-variant-numeric: tabular-nums; }
  .m.mono { font-size: 12px; color: var(--ink-2); }
  .m.warn { color: var(--warn); font-weight: 600; }
  .q { flex: 1 1 0; min-width: 0; overflow: hidden; text-overflow: ellipsis; color: var(--ink-3); font-size: var(--text-label); }
  .gr .tag { flex: none; }
  .det { padding: 10px 8px 14px; background: var(--fill); user-select: text; -webkit-user-select: text; }
  .adrs { padding: 8px 8px 10px; background: var(--fill); }
  .adl { display: grid; grid-template-columns: repeat(auto-fill, minmax(17ch, 1fr)); gap: 2px 10px; }
  .ad { text-align: left; padding: 3px 0; font: 400 12px/1.4 var(--font-mono); color: var(--ink-2); cursor: pointer; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; min-width: 0; }
  .ad:hover, .ad.on { color: var(--accent-ink); }
  .admore { margin-top: 8px; }
  .adrs .det { margin: 8px -8px -10px; }
  :global(html[data-motion="reduce"]) .fws, :global(html[data-motion="reduce"]) .gn :global(svg) { animation: none; transition: none; }
  @media (prefers-reduced-motion: reduce) { .fws { animation: none; } }
  @media (max-width: 700px) {
    .fgh { min-height: 44px; grid-template-columns: minmax(0, 1fr) auto; grid-template-areas: "n c" "m m"; }
    .gm { padding-left: 20px; white-space: normal; display: -webkit-box; -webkit-box-orient: vertical; -webkit-line-clamp: 2; line-clamp: 2; }
    .gr { min-height: 44px; padding: 5px 8px; }
    .tx { display: grid; row-gap: 2px; gap: 2px; }
    .m { max-width: none; }
    .heads .fws { padding-left: 12px; }
    .ad { padding: 6px 0; }
  }
</style>
