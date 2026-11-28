<script>
  import { errOf, finishing, retryNotice } from "../lib/agentchat.svelte.js";
  import { isCmd, liveStep, runStart, view } from "../lib/chatview.js";
  import { signInCommand } from "../lib/signin.js";
  import { diffLines } from "../lib/diff.js";
  import Icon from "./Icon.svelte";
  import Md from "./Md.svelte";
  import AskCard from "./AskCard.svelte";
  import { fmt, t } from "../lib/i18n.svelte.js";

  let { c, agent, onterm, onsignin = null } = $props();
  const I = $derived(fmt());
  let open = $state({});
  let now = $state(Date.now());
  const PEEK = 6;
  const nodes = $derived(view(c.items, { running: c.running, agentId: agent.id, fmt: errOf }));
  const step = $derived(c.running ? liveStep(nodes) : null);
  const since = $derived(c.running ? runStart(c.items) : 0);
  const retry = $derived(retryNotice(c));
  const tail = $derived(finishing(c));
  const signCmd = $derived(onsignin ? signInCommand(agent) : "");

  $effect(() => {
    if (!c.running) return;
    now = Date.now();
    const id = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(id);
  });

  const hm = at => (at ? new Date(at).toLocaleTimeString(I.lang, { hour: "2-digit", minute: "2-digit" }) : "");
  const count = s => (s ? s.replace(/\n$/, "").split("\n").length : 0);
  const peek = s => s.replace(/\n$/, "").split("\n").slice(0, PEEK).join("\n");
  const pretty = v => (v == null ? "" : typeof v === "string" ? v : JSON.stringify(v, null, 2));
  const flip = (k, cur) => (open[k] = !cur);
  const isOpen = (k, dflt) => (k in open ? open[k] : dflt);
  const stepsN = n => (n === 1 ? t("acv.step1") : t("acv.steps", { n: I.num(n) }));

  function span(ms) {
    const s = Math.max(0, Math.round(ms / 1000));
    if (s < 60) return I.dur(s);
    if (typeof Intl.DurationFormat !== "function") return s < 3600 ? `${Math.floor(s / 60)}m ${s % 60}s` : I.dur(s);
    return new Intl.DurationFormat(I.lang, { style: "narrow" }).format(s < 3600 ? { minutes: Math.floor(s / 60), seconds: s % 60 } : { hours: Math.floor(s / 3600), minutes: Math.floor((s % 3600) / 60) });
  }

  function figures(d) {
    if (!d) return "";
    const out = [];
    if (d.ms >= 1000) out.push(span(d.ms));
    if (d.turns) out.push(t("ag.turns", { n: d.turns }));
    if (d.tokens) out.push(t("ag.tokens", { n: I.num(d.tokens) }));
    if (d.cost) out.push(t("ag.cost", { v: I.num(d.cost, d.cost < 1 ? 4 : 2) }));
    return out.join(" · ");
  }

  function kinds(n) {
    const list = n.kinds.map(k => (k.n > 1 ? `${k.name} ×${k.n}` : k.name));
    return list.length > 3 ? list.slice(0, 3).join(" · ") + ` +${list.length - 3}` : list.join(" · ");
  }

  function label(s) {
    if (!s) return t("ag.working");
    if (s.k === "text") return t("acv.writing");
    if (s.k === "reason") return t("acv.thinking");
    return isCmd(s.it) ? "$ " + (s.it.show || "") : `${s.it.name} ${s.it.show && s.it.show !== s.it.name ? s.it.show : ""}`.trim();
  }

  function edits(input) {
    if (!input || typeof input !== "object") return null;
    if (typeof input.old_string === "string" && typeof input.new_string === "string") return diffLines(input.old_string, input.new_string);
    if (Array.isArray(input.edits) && input.edits.every(e => e && typeof e.old_string === "string")) return input.edits.flatMap(e => diffLines(e.old_string, e.new_string || ""));
    if (typeof input.content === "string" && (input.file_path || input.path)) return diffLines("", input.content);
    return null;
  }

  function rest(input, diff) {
    if (!input || typeof input !== "object") return input ? pretty(input) : "";
    const skip = new Set(diff ? ["old_string", "new_string", "edits", "content"] : []);
    const keys = Object.keys(input).filter(k => !skip.has(k));
    if (!keys.length) return "";
    if (keys.length === 1 && isCmd({ input })) return "";
    return pretty(Object.fromEntries(keys.map(k => [k, input[k]])));
  }

  const echoed = s => s.kids.some(k => k.k === "text" && (k.it.text || "").trim() === s.it.output.trim());

  function stepMeta(s) {
    const it = s.it;
    const out = [];
    const kids = s.kids.filter(k => k.k === "tool").length;
    if (s.sub && kids) out.push(stepsN(kids));
    if (it.exit != null && it.exit !== 0) out.push(t("ag.exit", { n: it.exit }));
    else if (it.error) out.push(t("app.failed"));
    if (!s.sub && it.output) out.push(t("ag.lines", { n: I.num(count(it.output)) }));
    return out.join(" · ");
  }
</script>

{#snippet item(it, i)}
  {#if it.t === "ask"}<AskCard item={it} {c} />{:else if it.t === "note"}<div class="note" data-t="note">{t(it.key)}</div>{:else}<div class="msg other" data-t={it.t}><div class="who">{it.t}<time>{hm(it.at)}</time></div><p>{it.text || it.question || pretty(it)}</p></div>{/if}
{/snippet}

{#snippet foot(f)}
  <div class="rend" class:bad={f.bad && !f.stop} class:stopped={!!f.stop} data-ok={f.done ? String(!!f.done.ok) : ""}>
    {#if f.stop}<b>{t("ag.stopped")}</b>{:else if f.bad}<b>{t("app.failed")}</b>{/if}
    <span class="afig">{figures(f.done)}</span>
    {#if f.raws.length}<button type="button" class="more" aria-expanded={!!open[f.key]} onclick={() => flip(f.key, open[f.key])}>{t("acv.details")} · {I.num(f.raws.length)}</button>{/if}
  </div>
  {#if open[f.key] && f.raws.length}<div class="raws">{#each f.raws as r, j (j)}<div><i>{r.kind}</i><pre>{r.text}</pre></div>{/each}</div>{/if}
{/snippet}

{#snippet one(s)}
  {@const key = "s" + s.i}
  {#if s.k === "reason"}
    {@const o = isOpen(key, false)}
    <div class="step rs" class:open={o}>
      <button type="button" class="sl" aria-expanded={o} onclick={() => flip(key, o)}><i class="g">∴</i><b>{t("acv.thought")}</b><span class="m">{t("ag.lines", { n: I.num(count(s.it.text)) })}</span></button>
      {#if o}<div class="io"><pre class="think">{s.it.text}</pre></div>{/if}
    </div>
  {:else if s.k === "text"}
    <div class="step say"><Md text={s.it.text} small /></div>
  {:else}
    {@const live = !s.it.done && c.running}
    {@const o = isOpen(key, s.sub && live)}
    {@const diff = !s.sub && o ? edits(s.it.input) : null}
    <div class="step" class:bad={s.it.error} class:open={o} class:run={live} class:sub={s.sub} data-tool={s.it.name}>
      <button type="button" class="sl" aria-expanded={o} onclick={() => flip(key, o)}>
        <i class="g">{s.sub ? "↳ " + s.it.name : isCmd(s.it) ? "$" : s.it.name}</i><b>{s.it.show || s.it.name}</b>
        <span class="m">{#if live}<em class="beat"></em>{/if}{stepMeta(s)}</span>
      </button>
      {#if s.sub && o}
        <div class="thread">
          {#each s.kids as k (k.i)}{@render one(k)}{/each}
          {#if s.it.output && !echoed(s)}<div class="io"><pre class="out">{s.it.output}</pre></div>{/if}
        </div>
      {:else if o}
        {@const extra = rest(s.it.input, diff)}
        <div class="io">
          {#if extra}<pre class="in">{extra}</pre>{/if}
          {#if diff && diff.length}<pre class="diff">{#each diff as d, j (j)}<span class={d.k === "+" ? "da" : d.k === "-" ? "dr" : "dc"}>{d.k} {d.t}</span>{/each}</pre>{/if}
          {#if s.it.output}<pre class="out">{s.it.output}</pre>{/if}
        </div>
      {:else if s.it.error && s.it.output}
        <div class="io peek"><pre class="out">{peek(s.it.output)}</pre></div>
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet acts(n)}
  {#if n.steps.length && n.thought}
    {#each n.steps as s (s.i)}{@render one(s)}{/each}
  {:else if n.steps.length}
    {@const o = isOpen(n.key, n.live)}
    {@const ms = (n.live ? now : n.end) - n.start}
    <div class="grp" class:live={n.live} class:open={o} class:bad={n.fail > 0} data-n={n.n}>
      <button type="button" class="gl" aria-expanded={o} onclick={() => flip(n.key, o)}>
        <Icon name="chevron" size={12} />
        <b>{stepsN(n.n)}</b>
        {#if n.live && n.current}<span class="k cur">{label(n.current)}</span>{:else}<span class="k">{kinds(n)}</span>{/if}
        <span class="r">{#if n.fail}<em class="x">{t("acv.failn", { n: I.num(n.fail) })}</em>{/if}{#if n.start && ms >= 1000}<time>{span(ms)}</time>{/if}</span>
      </button>
      {#if o}
        <div class="steps">{#each n.steps as s (s.i)}{@render one(s)}{/each}</div>
      {:else if n.pinned.length}
        <div class="steps pin">{#each n.pinned as s (s.i)}{@render one(s)}{/each}</div>
      {/if}
    </div>
  {/if}
  {#each n.pins as p (p.i)}
    <div class="ask perm"><div class="who">{p.it.tool}</div><p>{p.it.text}</p>
      {#if p.it.input}<code>{pretty(p.it.input)}</code>{/if}
      <div class="acts"><button type="button" class="btn btn-line btn-sm" onclick={onterm}><Icon name="terminal" size={13} />{t("ag.openterm")}</button></div>
    </div>
  {/each}
{/snippet}

{#if c.cut}<div class="work" id="accut">{t("ag.cut")}</div>{/if}
{#each nodes as n (n.key || n.k + n.i)}
  {#if n.k === "me"}
    <div class="msg me"><div class="who">{t("ag.you")}<time>{hm(n.it.at)}</time></div><p>{n.it.text}</p></div>
  {:else if n.k === "text"}
    {@const streaming = c.running && !tail && n === nodes[nodes.length - 1]}
    <div class="msg ag" class:streaming><div class="who">{agent.name}<time>{hm(n.it.at)}</time></div><Md text={n.it.text} live={streaming} />{#if n.foot}{@render foot(n.foot)}{/if}</div>
  {:else if n.k === "acts"}
    {@render acts(n)}
  {:else if n.k === "err"}
    <div class="ask err" class:warn={n.warn} class:signin={n.signin}>
      <div class="who">{n.signin ? t("ag.signin") : n.warn ? t("acv.warn") : t("ag.err")}</div>
      {#each n.lines as l, j (j)}<p>{l}</p>{/each}
      {#if n.signin && signCmd}<div class="acts"><button type="button" class="btn btn-line btn-sm signbtn" onclick={() => onsignin(signCmd, `${t("acv.signin")} · ${agent.name}`)}><Icon name="key" size={13} />{t("acv.signin")}</button></div>{/if}
      {#if n.foot}{@render foot(n.foot)}{/if}
    </div>
  {:else if n.k === "foot"}
    <div class="solo">{@render foot(n.foot)}</div>
  {:else if n.k === "item"}
    {@render item(n.it, n.i)}
  {/if}
{/each}
{#if c.running}
  <div class="work" id="acwork" class:tail><i></i><span class="lbl" class:shim={!tail && !retry && step && step.k === "tool"} class:retry={!!retry}>{tail ? t("acv.bgwork") : retry || label(step)}</span>{#if since}<time>{span(now - since)}</time>{/if}</div>
{/if}

<style>
  .msg p { white-space: pre-wrap; overflow-wrap: anywhere; }
  .note { padding: 2px 14px; font-size: var(--text-label); color: var(--ink-3); }
  .msg.other { background: none; box-shadow: inset 2px 0 0 var(--fill-heavy); }
  .msg.other p { font-size: 12px; color: var(--ink-2); }

  .rend { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 10px; margin-top: 10px; font-size: var(--text-label); color: var(--ink-3); font-variant-numeric: tabular-nums; }
  .rend b { font-weight: 600; letter-spacing: .1em; text-transform: uppercase; color: var(--ink-2); }
  .rend.bad b { color: var(--down); }
  .rend .afig:empty { display: none; }
  .rend .more { margin-left: auto; color: var(--ink-3); cursor: pointer; font: inherit; padding: 2px 0; text-decoration: underline dotted; text-underline-offset: 3px; }
  .rend .more:hover { color: var(--ink); }
  .solo { padding: 0 14px 4px; }
  .solo .rend { margin-top: 0; }
  .raws { margin-top: 8px; display: grid; gap: 4px; max-height: 40vh; overflow: auto; overscroll-behavior: contain; background: var(--fill); padding: 8px 10px; }
  .raws div { display: flex; gap: 10px; min-width: 0; }
  .raws i { font-style: normal; color: var(--ink-3); font-size: 10.5px; flex: none; min-width: 7ch; }
  .raws pre { font: 400 11px/1.5 var(--font-mono); color: var(--ink-2); white-space: pre-wrap; overflow-wrap: anywhere; min-width: 0; }

  .grp { min-width: 0; }
  .gl { width: 100%; display: flex; align-items: center; gap: 8px; min-height: 34px; padding: 4px 14px; color: var(--ink-2); font: 400 12px var(--font-ui); text-align: left; cursor: pointer; min-width: 0; transition: background var(--dur-fast) var(--ease); }
  .gl:hover { background: var(--fill); }
  .gl :global(svg) { flex: none; color: var(--ink-3); transition: transform var(--dur) var(--ease); }
  .grp.open > .gl :global(svg) { transform: rotate(90deg); }
  .gl b { font-weight: 600; color: var(--ink-2); flex: none; letter-spacing: .02em; }
  .gl .k { color: var(--ink-3); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .gl .k.cur { color: var(--ink); }
  .gl .r { margin-left: auto; display: flex; gap: 10px; align-items: center; flex: none; color: var(--ink-3); font-size: var(--text-label); font-variant-numeric: tabular-nums; }
  .gl .x { font-style: normal; color: var(--down); display: inline-flex; align-items: center; gap: 6px; }
  .gl .x::before { content: ""; width: 6px; height: 6px; background: var(--down); }
  .grp.live > .gl b { color: var(--ink); }
  .steps { display: grid; gap: 1px; margin: 0 0 4px 20px; padding-left: 8px; box-shadow: inset 1px 0 0 var(--fill-heavy); animation: open-in var(--dur) var(--ease); }
  .steps.pin { animation: none; }
  @keyframes open-in { from { opacity: 0; transform: translateY(-4px); } to { opacity: 1; transform: none; } }

  .step { min-width: 0; }
  .sl { width: 100%; display: flex; align-items: baseline; gap: 10px; min-height: 30px; padding: 6px 10px; text-align: left; cursor: pointer; font: 400 12px/1.4 var(--font-mono); color: var(--ink); min-width: 0; }
  .sl:hover { background: var(--fill); }
  .step.open > .sl { background: var(--fill-strong); }
  .sl .g { font-style: normal; color: var(--ink-3); flex: none; max-width: 16ch; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sl b { font-weight: 450; min-width: 0; flex: 1; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .sl .m { color: var(--ink-3); font-size: 11px; white-space: nowrap; flex: none; display: inline-flex; align-items: center; gap: 6px; }
  .step.bad > .sl .g, .step.bad > .sl .m { color: var(--down); }
  .step.bad > .sl { box-shadow: inset 2px 0 0 var(--down); }
  .step.sub > .sl .g { color: var(--accent-ink); }
  .step.sub > .sl b { font-weight: 550; }
  .step.rs > .sl b { color: var(--ink-3); font-weight: 400; }
  .step.say { padding: 6px 10px 8px; }
  .io { display: grid; gap: 1px; margin-bottom: 4px; }
  .io pre { margin: 0; padding: 8px 10px; background: var(--surface); font: 400 11.5px/1.55 var(--font-mono); color: var(--ink-2); white-space: pre-wrap; overflow-wrap: anywhere; max-height: 52vh; overflow: auto; overscroll-behavior: contain; }
  .io pre.in { color: var(--ink); }
  .io pre.think { color: var(--ink-3); }
  .io.peek pre { max-height: none; overflow: hidden; color: var(--down); background: none; padding-top: 0; }
  .io pre.diff { white-space: pre; overflow-x: auto; }
  .diff span { display: block; min-width: max-content; }
  .diff .da { background: var(--ok-soft); color: var(--ink); }
  .diff .dr { background: var(--down-soft); color: var(--ink); }
  .thread { margin: 0 0 4px 14px; padding-left: 8px; box-shadow: inset 1px 0 0 var(--accent); display: grid; gap: 1px; }

  .ask p { white-space: pre-wrap; overflow-wrap: anywhere; }
  .ask p + p { margin-top: 4px; }
  .ask code { white-space: pre-wrap; overflow-wrap: anywhere; }
  .ask.err { box-shadow: inset 3px 0 0 var(--down); }
  .ask.err .who { color: var(--down); }
  .ask.err.warn { box-shadow: inset 3px 0 0 var(--warn); }
  .ask.err.warn .who { color: var(--warn); }
  .ask.err p { color: var(--ink); font: 400 12.5px/1.55 var(--font-mono); }

  .beat, .work i { display: inline-block; width: 6px; height: 6px; background: var(--accent); flex: none; animation: beat 1.2s var(--ease) infinite; }
  @keyframes beat { 0%, 100% { opacity: 1; transform: scale(1); } 50% { opacity: .25; transform: scale(.7); } }
  .work { display: flex; align-items: center; gap: 10px; color: var(--ink-3); font-size: 11.5px; padding: 6px 14px; min-width: 0; }
  .work .lbl { color: var(--ink-2); min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .work .lbl.retry { color: var(--warn); }
  .work.tail .lbl { color: var(--ink-3); }
  .work.tail i { background: var(--ink-3); }
  .work time { margin-left: auto; font-variant-numeric: tabular-nums; flex: none; }
  .shim { background: linear-gradient(90deg, var(--ink-3) 0%, var(--ink-3) 35%, var(--ink) 50%, var(--ink-3) 65%, var(--ink-3) 100%); background-size: 300% 100%; -webkit-background-clip: text; background-clip: text; -webkit-text-fill-color: transparent; animation: shim 2.4s linear infinite; }
  @keyframes shim { from { background-position: 100% 0; } to { background-position: 0 0; } }

  :global(html[data-motion="reduce"]) .beat, :global(html[data-motion="reduce"]) .work i, :global(html[data-motion="reduce"]) .steps { animation: none; }
  :global(html[data-motion="reduce"]) .gl :global(svg) { transition: none; }
  :global(html[data-motion="reduce"]) .shim { animation: none; -webkit-text-fill-color: currentColor; background: none; }
  @media (prefers-reduced-motion: reduce) { .beat, .work i, .steps { animation: none; } .shim { animation: none; -webkit-text-fill-color: currentColor; background: none; } }
  @media (max-width: 700px) {
    .gl { min-height: 40px; padding: 4px 12px; }
    .sl { min-height: 38px; align-items: center; }
    .steps { margin-left: 14px; padding-left: 4px; }
    .thread { margin-left: 8px; padding-left: 4px; }
  }
</style>
