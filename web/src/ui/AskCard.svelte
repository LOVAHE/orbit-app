<script>
  import { askLive, respond } from "../lib/agentchat.svelte.js";
  import { errText, t } from "../lib/i18n.svelte.js";

  let { item, c } = $props();
  let picked = $state({});
  let typed = $state({});
  let more = $state(false);

  const word = (pre, k) => {
    const s = t(pre + k);
    return s === pre + k ? k : s;
  };
  const head = $derived(word("ask.k.", item.kind || "other"));
  const live = $derived(askLive(c, item));
  const busy = $derived(item.state === "send");
  const labelOf = o => o.label || word("ask.o.", o.key);
  const chosen = $derived.by(() => {
    if (item.label) return item.label;
    const o = item.options.find(x => x.key === item.key);
    return o ? labelOf(o) : "";
  });
  const long = $derived((item.detail || "").split("\n").length > 6);

  const multi = q => q.input === "multi";
  const isOn = (q, label) => (multi(q) ? (picked[q.id] || []).includes(label) : picked[q.id] === label);
  const has = q => (multi(q) ? (picked[q.id] || []).length > 0 : !!((typed[q.id] || "").trim() || picked[q.id]));

  function answers() {
    const out = {};
    for (const q of item.questions) {
      if (multi(q)) {
        if (has(q)) out[q.id] = [...picked[q.id]];
        continue;
      }
      const own = (typed[q.id] || "").trim();
      const v = own || picked[q.id] || "";
      if (v) out[q.id] = [v];
    }
    return out;
  }
  const filled = $derived(item.questions.every(q => !q.required || has(q)));
  const anyFilled = $derived(item.questions.some(has));

  const choose = i => live && !busy && respond(c, item, { choice: i, answers: answers() });
  const submit = () => live && !busy && anyFilled && respond(c, item, { answers: answers() });
  const tap = (q, label) => {
    if (!live || busy) return;
    if (multi(q)) {
      const cur = picked[q.id] || [];
      picked[q.id] = cur.includes(label) ? cur.filter(x => x !== label) : [...cur, label];
      return;
    }
    picked[q.id] = picked[q.id] === label ? "" : label;
    if (picked[q.id]) typed[q.id] = "";
  };
  const lead = $derived(item.options.findIndex(o => o.tone === "allow"));
  const toneOf = i => (i === lead ? "btn-primary" : item.options[i].tone === "stop" ? "btn-danger" : "btn-secondary");
  const END = { deny: 1, stop: 2 };
</script>

<div class="ask duo" class:settled={!live} data-ask={item.id} data-kind={item.kind} data-state={live ? item.state : item.state === "wait" || item.state === "send" ? "gone" : item.state}>
  <div class="who">{head}</div>
  {#if item.title}<code class="ttl">{item.title}</code>{/if}
  {#if item.text}<p class="q">{item.text}</p>{/if}
  {#if item.detail}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <pre class="dt" class:cut={long && !more} onclick={() => (more = true)}>{item.detail}</pre>
  {/if}
  {#each item.questions as q (q.id)}
    <div class="qa" data-q={q.id}>
      {#if q.title}<b>{q.title}</b>{/if}
      {#if q.text}<p>{q.text}</p>{/if}
      {#if q.options.length}
        <div class="chips" role="group" aria-label={q.title || q.text || undefined}>
          {#each q.options as o, j (j)}
            <button type="button" class="chip" class:on={isOn(q, o.label)} disabled={!live || busy} aria-pressed={isOn(q, o.label)} onclick={() => tap(q, o.label)}><span>{o.label}</span>{#if o.description}<i>{o.description}</i>{/if}</button>
          {/each}
        </div>
      {/if}
      {#if q.other && live}
        <label class="field"><input type={q.secret ? "password" : q.input === "number" ? "number" : "text"} autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" aria-label={q.title || q.text || t(q.input === "note" ? "ask.note" : "ask.other")} placeholder={t(q.input === "note" ? "ask.note" : "ask.other")} disabled={busy} bind:value={typed[q.id]} oninput={() => (picked[q.id] = "")} /></label>
      {/if}
    </div>
  {/each}
  {#if live}
    {#snippet opt(o, i)}<button type="button" class="btn btn-sm {toneOf(i)}" data-key={o.key} disabled={busy || (o.tone === "allow" && !filled)} onclick={() => choose(i)}><span>{labelOf(o)}</span>{#if o.note}<i>{o.note}</i>{/if}</button>{/snippet}
    <div class="acts">
      {#if item.options.length}
        {#each item.options as o, i (i)}{#if !END[o.tone]}{@render opt(o, i)}{/if}{/each}
        {#if item.options.some(o => END[o.tone])}<span class="btn-end">{#each item.options.map((o, i) => [o, i]).filter(([o]) => END[o.tone]).sort((a, b) => END[a[0].tone] - END[b[0].tone]) as [o, i] (i)}{@render opt(o, i)}{/each}</span>{/if}
      {:else}
        <button type="button" class="btn btn-sm btn-primary" data-key="send" disabled={busy || !anyFilled || !filled} onclick={submit}>{t("ask.send")}</button>
      {/if}
    </div>
    <div class="st" class:bad={!!item.fail}><i></i>{item.fail ? errText(item.fail) : busy ? t("ask.sending") : t("ask.wait")}</div>
  {:else if item.state === "done" || item.state === "sent"}
    <div class="st done">{chosen ? t("ask.chose", { v: chosen }) : t("ask.answered")}</div>
  {:else}
    <div class="st off">{t("ask.gone")}</div>
  {/if}
</div>

<style>
  .ask.duo { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; }
  .ask.duo.settled { box-shadow: inset 3px 0 0 var(--line, var(--fill)); }
  .ask.duo.settled .who { color: var(--ink-3); }
  .ask.duo .who { margin-bottom: 0; }
  .ask .ttl { margin: 2px 0 0; white-space: pre-wrap; overflow-wrap: anywhere; }
  .ask .q { color: var(--ink); white-space: pre-wrap; overflow-wrap: anywhere; }
  .dt { margin: 0; padding: 7px 9px; background: var(--fill); font: 400 12px/1.45 var(--font-mono); color: var(--ink-2); white-space: pre-wrap; overflow-wrap: anywhere; max-height: 40vh; overflow: auto; }
  .dt.cut { max-height: 7.5em; overflow: hidden; cursor: pointer; -webkit-mask-image: linear-gradient(#000 70%, transparent); mask-image: linear-gradient(#000 70%, transparent); }
  .qa { display: grid; gap: 6px; margin-top: 4px; }
  .qa b { font-size: 13px; font-weight: 600; }
  .qa p { margin: 0; }
  .chips { display: flex; flex-wrap: wrap; gap: 6px; }
  .chip { display: grid; text-align: left; gap: 1px; padding: 7px 11px; background: var(--fill); border: 0; border-radius: var(--radius-sm); color: var(--ink); font: 500 13px var(--font-sans); cursor: pointer; transition: background var(--dur) var(--ease), box-shadow var(--dur) var(--ease); }
  .chip i { font-style: normal; font-size: 11.5px; color: var(--ink-3); font-weight: 400; }
  .chip.on { background: var(--surface); color: var(--ink); box-shadow: inset 0 0 0 1.5px var(--accent); }
  .chip.on i { color: var(--ink-3); opacity: 1; }
  .chip:disabled { cursor: default; opacity: 0.6; }
  .qa .field input { font-size: 16px; }
  .ask .acts { flex-wrap: wrap; margin-top: 6px; }
  .acts .btn { flex-direction: column; align-items: flex-start; height: auto; min-height: 32px; padding-top: 6px; padding-bottom: 6px; gap: 1px; }
  .acts .btn i { font-style: normal; font: 400 11px var(--font-mono); opacity: 0.75; overflow-wrap: anywhere; white-space: normal; text-align: left; }
  .st { display: flex; align-items: center; gap: 8px; font-size: 11.5px; color: var(--warn); }
  .st i { width: 6px; height: 6px; background: var(--warn); animation: pulse 1.4s ease-in-out infinite; }
  .st.bad { color: var(--down); }
  .st.bad i { background: var(--down); animation: none; }
  .st.done { color: var(--ink-2); }
  .st.off { color: var(--ink-3); }
  @keyframes pulse { 50% { opacity: 0.25; } }
  :global(html[data-motion="reduce"]) .st i { animation: none; }
  @media (max-width: 560px) {
    .ask .acts { display: grid; grid-template-columns: minmax(0, 1fr); }
    .ask .acts .btn-end { display: contents; }
    .acts .btn { width: 100%; justify-content: center; align-items: center; }
    .acts .btn i { text-align: center; }
  }
</style>
