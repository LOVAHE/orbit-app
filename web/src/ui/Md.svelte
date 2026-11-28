<script>
  import Icon from "./Icon.svelte";
  import { parse } from "../lib/md.js";
  import { t } from "../lib/i18n.svelte.js";
  import { copyText } from "../lib/shell.js";

  let { text = "", live = false, small = false } = $props();
  const tree = $derived(parse(text, live));
  let copied = $state(-1);
  let seq = 0;

  function copy(code, key) {
    copyText(code).then(ok => {
      if (!ok) return;
      copied = key;
      const mine = ++seq;
      setTimeout(() => mine === seq && (copied = -1), 1400);
    });
  }
</script>

{#snippet inl(nodes)}{#each nodes as n, k (k)}{#if n.t === "text"}{n.v}{:else if n.t === "b"}<strong>{@render inl(n.c)}</strong>{:else if n.t === "i"}<em>{@render inl(n.c)}</em>{:else if n.t === "s"}<s>{@render inl(n.c)}</s>{:else if n.t === "code"}<code>{n.v}</code>{:else if n.t === "a"}<a href={n.href} target="_blank" rel="noopener noreferrer">{@render inl(n.c)}</a>{:else if n.t === "br"}<br />{/if}{/each}{/snippet}

{#snippet blocks(list, path)}
  {#each list as b, k (k)}
    {#if b.t === "p"}
      <p>{@render inl(b.c)}</p>
    {:else if b.t === "h"}
      <div class="h h{Math.min(b.n, 4)}" role="heading" aria-level={b.n}>{@render inl(b.c)}</div>
    {:else if b.t === "code"}
      {@const key = path + "." + k}
      <div class="code" class:open={b.open}>
        <div class="ch"><span>{b.lang}</span><button type="button" class="cp" onclick={() => copy(b.text, key)}><Icon name={copied === key ? "check" : "copy"} size={12} />{copied === key ? t("acv.copied") : t("app.copy")}</button></div>
        <pre><code>{b.text}</code></pre>
      </div>
    {:else if b.t === "ul" || b.t === "ol"}
      <svelte:element this={b.t} class="lst" start={b.t === "ol" && b.start !== 1 ? b.start : undefined} style={b.t === "ol" ? `--w:${String(b.start + b.items.length - 1).length + 1}ch` : undefined}>
        {#each b.items as it, j (j)}
          <li class:task={it.task !== null} class:on={it.task === true} value={b.t === "ol" ? b.start + j : undefined}>
            {#if it.task !== null}<i class="box" aria-hidden="true">{#if it.task}<Icon name="check" size={10} sw={2.5} />{/if}</i>{/if}
            <div class="li">{@render blocks(it.blocks, path + "." + k + "." + j)}</div>
          </li>
        {/each}
      </svelte:element>
    {:else if b.t === "quote"}
      <blockquote>{@render blocks(b.blocks, path + "." + k)}</blockquote>
    {:else if b.t === "table"}
      <div class="tw">
        <table>
          <thead><tr>{#each b.head as c, j (j)}<th style:text-align={b.align[j] || null}>{@render inl(c)}</th>{/each}</tr></thead>
          <tbody>{#each b.rows as r, ri (ri)}<tr>{#each r as c, j (j)}<td style:text-align={b.align[j] || null}>{@render inl(c)}</td>{/each}</tr>{/each}</tbody>
        </table>
      </div>
    {:else if b.t === "hr"}
      <div class="hr" role="separator"><i></i><i></i><i></i></div>
    {/if}
  {/each}
{/snippet}

<div class="md" class:small class:live>{@render blocks(tree, "r")}</div>

<style>
  .md { font-size: 13px; line-height: 1.65; color: var(--ink); overflow-wrap: anywhere; min-width: 0; }
  .md.small { font-size: 12px; line-height: 1.6; color: var(--ink-2); }
  .md > :global(* + *), .md :global(.li > * + *), .md :global(blockquote > * + *) { margin-top: 10px; }
  .md :global(p) { white-space: normal; }
  .md :global(strong) { font-weight: 650; color: var(--ink); }
  .md :global(em) { font-style: italic; }
  .md :global(s) { color: var(--ink-3); }
  .md :global(a) { color: var(--accent-ink); text-decoration: underline; text-decoration-thickness: 1px; text-underline-offset: 3px; text-decoration-color: var(--accent); }
  .md :global(a:hover) { background: var(--accent-soft); }
  .md :global(:not(pre) > code) { font: 500 .93em var(--font-mono); background: var(--fill-strong); padding: 1px 5px; color: var(--ink); white-space: break-spaces; }
  .md :global(.h) { font-weight: 650; color: var(--ink); line-height: 1.4; }
  .md :global(.h1) { font-size: 16px; letter-spacing: -0.01em; }
  .md :global(.h2) { font-size: 14px; }
  .md :global(.h3), .md :global(.h4) { font-size: var(--text-label); letter-spacing: .1em; text-transform: uppercase; color: var(--ink-2); }
  .md > :global(* + .h) { margin-top: 18px; }
  .md :global(.h + *) { margin-top: 6px; }
  .md :global(.code) { background: var(--fill); min-width: 0; }
  .md :global(.ch) { display: flex; align-items: center; justify-content: space-between; gap: 8px; height: 28px; padding: 0 4px 0 10px; font-size: 10.5px; letter-spacing: .1em; text-transform: uppercase; color: var(--ink-3); }
  .md :global(.cp) { display: inline-flex; align-items: center; gap: 5px; height: 24px; padding: 0 8px; color: var(--ink-3); cursor: pointer; font: inherit; letter-spacing: .06em; }
  .md :global(.cp:hover) { color: var(--ink); background: var(--fill-strong); }
  .md :global(pre) { margin: 0; padding: 2px 12px 11px; overflow-x: auto; overscroll-behavior-x: contain; font: 400 12px/1.6 var(--font-mono); color: var(--ink); white-space: pre; tab-size: 4; }
  .md :global(.lst) { list-style: none; padding: 0; margin-left: 0; }
  .md :global(.lst > li) { position: relative; padding-left: 20px; }
  .md :global(.lst > li + li) { margin-top: 4px; }
  .md :global(ul.lst > li:not(.task))::before { content: ""; position: absolute; left: 5px; top: .72em; width: 5px; height: 5px; background: var(--ink-3); }
  .md :global(ul.lst ul.lst > li:not(.task))::before { background: none; box-shadow: inset 0 0 0 1px var(--ink-3); }
  .md :global(ol.lst) { counter-reset: none; }
  .md :global(ol.lst > li) { padding-left: calc(var(--w, 2ch) + 8px); }
  .md :global(ol.lst > li)::before { content: attr(value) "."; position: absolute; left: 0; width: var(--w, 2ch); text-align: right; color: var(--ink-3); font-variant-numeric: tabular-nums; }
  .md :global(.lst .lst) { margin-top: 4px; }
  .md :global(.box) { position: absolute; left: 1px; top: .32em; width: 13px; height: 13px; display: grid; place-items: center; box-shadow: inset 0 0 0 1.5px var(--ink-3); color: var(--on-accent); }
  .md :global(li.on > .box) { background: var(--accent); box-shadow: none; }
  .md :global(li.on > .li) { color: var(--ink-2); }
  .md :global(blockquote) { margin: 0; padding: 2px 0 2px 14px; box-shadow: inset 2px 0 0 var(--fill-heavy); color: var(--ink-2); }
  .md :global(.tw) { overflow-x: auto; overscroll-behavior-x: contain; max-width: 100%; }
  .md :global(table) { border-collapse: collapse; overflow-wrap: normal; font-size: 12px; font-variant-numeric: tabular-nums; min-width: 100%; }
  .md :global(th) { text-align: left; font-weight: 500; font-size: var(--text-label); letter-spacing: .04em; color: var(--ink-3); padding: 0 16px 6px 0; white-space: nowrap; vertical-align: bottom; }
  .md :global(td) { padding: 5px 16px 5px 0; vertical-align: top; min-width: 6ch; }
  .md :global(tbody tr:nth-child(odd) td) { background: var(--fill); }
  .md :global(tbody td:first-child), .md :global(th:first-child) { padding-left: 8px; }
  .md :global(th:last-child), .md :global(td:last-child) { padding-right: 8px; }
  .md :global(.hr) { display: flex; justify-content: center; gap: 10px; padding: 6px 0; }
  .md :global(.hr i) { width: 4px; height: 4px; background: var(--ink-3); }
  .md.live > :global(:last-child) { animation: md-in var(--dur) var(--ease); }
  @keyframes md-in { from { opacity: .35; } to { opacity: 1; } }
  :global(html[data-motion="reduce"]) .md.live > :global(:last-child) { animation: none; }
</style>
