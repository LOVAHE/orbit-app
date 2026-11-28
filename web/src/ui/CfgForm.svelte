<script>
  import { untrack } from "svelte";
  import { errText, t } from "../lib/i18n.svelte.js";
  import { FIVE, FLAGS, SUBF, TITLES, errKey, formApply, formModel, schedText } from "../lib/cfgform.svelte.js";

  let { server, path, form, before, text, onchange, hold } = $props();
  let model = $state(null);
  let pend = $state({});
  let errs = $state({});
  let open = $state("");
  let adding = $state("");
  let forms = $state([]);
  let fail = $state("");
  let busy = $state(false);
  let cur = null;
  let curBase = null;
  let seq = 0;
  let timer = null;

  const keyOf = (id, k) => `${id}|${k}`;
  const ix = i => String(i + 1).padStart(2, "0");
  const DIRECT = { on: 1, value: 1 };

  function baseOf(it, k) {
    if (k === "on") return it.on;
    if (k === "value") return it.value;
    const f = (it.fields || []).find(x => x.k === k);
    return f ? f.v : "";
  }

  function val(it, k) {
    const p = pend[keyOf(it.id, k)];
    if (!p) return baseOf(it, k);
    return k === "on" ? p.on : p.v;
  }

  const dirty = it => Object.keys(pend).some(k => k.startsWith(it.id + "|"));
  const errOf = id => Object.entries(errs).find(([k]) => k.startsWith(id + "|"));

  async function load(x) {
    cur = x;
    curBase = before;
    clearTimeout(timer);
    pend = {};
    errs = {};
    forms = [];
    open = "";
    adding = "";
    fail = "";
    try {
      const m = await formModel(path, form, x, before);
      if (cur === x) model = m;
    } catch (e) {
      if (cur === x) fail = errText(e.message, server);
    }
  }

  $effect(() => {
    const x = text;
    const b = before;
    untrack(() => (x !== cur || b !== curBase) && load(x));
  });

  function put(it, k, v) {
    const key = keyOf(it.id, k);
    const next = { ...pend };
    if (v === baseOf(it, k)) delete next[key];
    else next[key] = k === "on" ? { op: "on", id: it.id, on: v } : k === "value" ? { op: "set", id: it.id, v } : { op: "field", id: it.id, k, v };
    pend = next;
    if (errs[key]) {
      const e = { ...errs };
      delete e[key];
      errs = e;
    }
    clearTimeout(timer);
    timer = setTimeout(() => flush(false), 350);
  }

  async function send(extra, final) {
    clearTimeout(timer);
    const snap = pend;
    const adds = final ? forms.map(f => ({ op: "add", key: f.key, group: f.group, tpl: f.tpl, fields: { ...f.vals } })) : [];
    const edits = [...Object.values(snap), ...extra, ...adds];
    if (!edits.length) return true;
    const shape = extra.length || adds.length;
    busy = true;
    let r;
    try {
      r = await formApply(path, form, cur, before, edits);
    } catch (e) {
      fail = errText(e.message, server);
      return false;
    } finally {
      busy = false;
    }
    if (r.errors.length) {
      errs = Object.fromEntries(r.errors.map(e => [keyOf(e.id, e.k), e.code]));
      return false;
    }
    const next = {};
    if (!shape) for (const [k, v] of Object.entries(pend)) if (snap[k] !== v) next[k] = v;
    cur = r.text;
    model = r.model;
    pend = next;
    errs = {};
    if (shape) {
      open = "";
      if (final) forms = [];
    }
    onchange(r.text);
    return !Object.keys(next).length;
  }

  const flush = final => send([], final);
  $effect(() => {
    const h = hold;
    untrack(() => h && h(() => flush(true)));
    return () => h && h(null);
  });

  const toggle = it => !it.ro && (open = open === it.id ? "" : it.id);
  const removeItem = it => send([{ op: "remove", id: it.id }], false);
  const removeBlock = g => send([{ op: "remove", id: g.id }], false);

  function choose(group, tp) {
    adding = "";
    if (!tp.fields.length) {
      send([{ op: "add", key: `t${++seq}`, group, tpl: tp.id, fields: {} }], false);
      return;
    }
    forms = [...forms, { key: `t${++seq}`, group, tpl: tp.id, vals: Object.fromEntries(tp.fields.map(f => [f.k, f.def])) }];
  }

  async function insert(f) {
    const ok = await send([{ op: "add", key: f.key, group: f.group, tpl: f.tpl, fields: { ...f.vals } }], false);
    if (ok || !Object.keys(errs).some(k => k.startsWith(f.key + "|"))) forms = forms.filter(x => x.key !== f.key);
  }

  function setForm(f, k, v) {
    f.vals[k] = v;
    const key = keyOf(f.key, k);
    if (errs[key]) {
      const e = { ...errs };
      delete e[key];
      errs = e;
    }
  }

  const dropForm = f => (forms = forms.filter(x => x.key !== f.key));
  const tplOf = id => model.templates.find(x => x.id === id);
  const listFor = g => model.templates.filter(tp => !tp.block && (tp.on ? tp.on.includes(g.tag) : !(g.kind === "block" && tp.top)));
  const blockList = () => model.templates.filter(tp => tp.block);
  const titleOf = g => (g.kind === "part" ? g.title || t(TITLES[model.format]) : g.title);
  const tops = m => m.groups.filter(g => !g.parent);
  const subs = (m, g) => m.groups.filter(x => x.parent === g.id);

  function setPart(it, parts, i, v) {
    const next = [...parts];
    next[i] = v.trim();
    put(it, "sched", next.join(" "));
  }

  const inp = { autocomplete: "off", autocorrect: "off", autocapitalize: "off", spellcheck: "false" };
</script>

{#snippet err(id)}
  {@const e = errOf(id)}
  {#if e}<div class="err">{t(errKey(e[1]))}</div>{/if}
{/snippet}

{#snippet remove(it)}
  <div class="arow"><button type="button" class="btn btn-sm btn-secondary" data-act="remove" disabled={busy} onclick={() => removeItem(it)}>{t("fm.remove")}</button></div>
{/snippet}

{#snippet field(it, k, label)}
  <div class="lf"><span>{label}</span><label class="field"><input {...inp} value={val(it, k)} data-k={k} aria-label={label} oninput={e => put(it, k, e.currentTarget.value)} /></label></div>
{/snippet}

{#snippet adder(group, list)}
  {#if adding === group}
    <div class="addl">
      {#each list as tp (tp.id)}
        <button type="button" class="ar" data-tpl={tp.id} onclick={() => choose(group, tp)}><b>{t(tp.label)}</b><small>{t(tp.desc)}</small></button>
      {/each}
    </div>
  {/if}
  {#each forms.filter(f => f.group === group) as f (f.key)}
    {@const tp = tplOf(f.tpl)}
    <div class="tform" class:bad={!!errOf(f.key)} data-key={f.key} data-tplform={f.tpl}>
      <b class="th">{t(tp.label)}</b>
      {#each tp.fields as fd (fd.k)}
        {@const code = errs[keyOf(f.key, fd.k)]}
        <div class="lf" class:bad={!!code}>
          <span>{t(fd.label)}</span>
          {#if fd.kind === "dow"}
            <div class="tags">{#each fd.opts as o}<button type="button" class="tag xs clickable" class:accent={f.vals[fd.k] === o} data-v={o} onclick={() => setForm(f, fd.k, o)}>{t(`fm.d${o}`)}</button>{/each}</div>
          {:else}
            <label class="field"><input {...inp} value={f.vals[fd.k]} data-f={fd.k} aria-label={t(fd.label)} oninput={e => setForm(f, fd.k, e.currentTarget.value)} /></label>
          {/if}
          {#if code}<em>{t(errKey(code))}</em>{/if}
        </div>
      {/each}
      {#if errOf(f.key) && !tp.fields.some(fd => errs[keyOf(f.key, fd.k)])}<div class="err">{t(errKey(errOf(f.key)[1]))}</div>{/if}
      <div class="arow">
        <button type="button" class="btn btn-sm btn-primary" data-act="insert" disabled={busy} onclick={() => insert(f)}>{t("fm.insert")}</button>
        <button type="button" class="btn btn-sm btn-secondary" data-act="cancel" onclick={() => dropForm(f)}>{t("fm.cancel")}</button>
      </div>
    </div>
  {/each}
  {#if list.length || group === "@"}<button type="button" class="addrow" data-add={group} onclick={() => (adding = adding === group ? "" : group)}><span>+</span>{t(group === "@" ? (model.format === "compose" ? "fm.newsvc" : "fm.block") : "fm.add")}</button>{/if}
{/snippet}

{#snippet row(it)}
          {@const on = val(it, "on")}
          {#if it.kind === "raw"}
            <div class="raw" data-id={it.id}>{it.value}</div>
          {:else if it.kind === "job"}
            {@const sched = val(it, "sched")}
            {@const parts = sched.trim().split(/\s+/)}
            <div class="crow sched" class:off={!on} class:chg={it.chg || dirty(it)} class:bad={!!errOf(it.id)} class:open={open === it.id} data-id={it.id} data-name={it.name}>
              <button type="button" class="tg" class:on role="switch" aria-checked={on} aria-label={it.value} onclick={() => put(it, "on", !on)}><i></i></button>
              <button type="button" class="nm" onclick={() => toggle(it)}><b>{schedText(t, it.sched, it.name)}</b><code>{val(it, "cmd")}</code></button>
              {@render err(it.id)}
              {#if open === it.id}
                <div class="ed">
                  <div class="tags">{#each it.presets as p (p.k)}<button type="button" class="tag xs clickable" class:accent={sched === p.v} data-p={p.k} onclick={() => put(it, "sched", p.v)}>{t(`fm.p.${p.k}`)}</button>{/each}</div>
                  {#if parts.length === 5}
                    <div class="five">{#each parts as x, i}<div class="lf"><span>{t(FIVE[i])}</span><label class="field"><input {...inp} value={x} data-i={i} aria-label={t(FIVE[i])} oninput={e => setPart(it, parts, i, e.currentTarget.value)} /></label></div>{/each}</div>
                  {:else}
                    {@render field(it, "sched", t("fm.f.sched"))}
                  {/if}
                  {#if it.fields.some(f => f.k === "user")}{@render field(it, "user", t("fm.f.user"))}{/if}
                  {@render field(it, "cmd", t("fm.f.cmd"))}
                  {@render remove(it)}
                </div>
              {/if}
            </div>
          {:else if it.kind === "listen" || it.kind === "upsrv"}
            <div class="crow" class:off={!on} class:chg={it.chg || dirty(it)} class:bad={!!errOf(it.id)} class:open={open === it.id} data-id={it.id} data-name={it.name}>
              <button type="button" class="tg" class:on role="switch" aria-checked={on} aria-label={it.name} onclick={() => put(it, "on", !on)}><i></i></button>
              <button type="button" class="nm" onclick={() => toggle(it)}><b>{it.name}</b><small class="mono">{it.value}</small></button>
              <div></div>
              {@render err(it.id)}
              {#if open === it.id}
                <div class="ed">
                  <div class="two">{#each SUBF[it.kind] as k (k)}{@render field(it, k, t(`fm.f.${k}`))}{/each}</div>
                  <div class="flags">
                    {#each FLAGS[it.kind] as k (k)}
                      {@const fo = val(it, k) === "on"}
                      <div class="flag"><button type="button" class="tg" class:on={fo} role="switch" aria-checked={fo} data-f={k} aria-label={t(`fm.f.${k}`)} onclick={() => put(it, k, fo ? "off" : "on")}><i></i></button><span>{t(`fm.f.${k}`)}</span></div>
                    {/each}
                  </div>
                  {@render remove(it)}
                </div>
              {/if}
            </div>
          {:else if it.kind === "host" || it.kind === "mount"}
            <div class="crow" class:off={!on} class:chg={it.chg || dirty(it)} class:bad={!!errOf(it.id)} class:open={open === it.id} data-id={it.id} data-name={it.name}>
              <button type="button" class="tg" class:on role="switch" aria-checked={on} aria-label={it.name} onclick={() => put(it, "on", !on)}><i></i></button>
              <button type="button" class="nm" onclick={() => toggle(it)}>
                {#if it.kind === "host"}<b>{val(it, "addr")}</b><small class="mono">{val(it, "names")}</small>{:else}<b>{val(it, "mnt")}</b><small class="mono">{val(it, "dev")} · {val(it, "type")}</small>{/if}
              </button>
              {@render err(it.id)}
              {#if open === it.id}
                <div class="ed" class:grid={it.kind === "mount"}>
                  {#each it.fields as f (f.k)}{@render field(it, f.k, t(`fm.f.${f.k}`))}{/each}
                  {@render remove(it)}
                </div>
              {/if}
            </div>
          {:else}
            {@const v = val(it, "value")}
            <div class="crow" class:off={!on} class:ro={it.ro} class:chg={it.chg || dirty(it)} class:bad={!!errOf(it.id)} class:open={open === it.id} data-id={it.id} data-name={it.name}>
              <button type="button" class="tg" class:on role="switch" aria-checked={on} aria-label={it.name} disabled={it.ro} onclick={() => put(it, "on", !on)}><i></i></button>
              <button type="button" class="nm" disabled={it.ro} onclick={() => toggle(it)}><b>{it.name}</b>{#if it.label}<small>{t(it.label)}</small>{/if}</button>
              <div class="val">
                {#if it.ctl === "bool"}
                  <nav class="seg">{#each it.opts as o}<button type="button" class:on={v === o} data-v={o} onclick={() => put(it, "value", o)}>{o}</button>{/each}</nav>
                {:else if it.ctl === "enum"}
                  <button type="button" class="pick" disabled={it.ro} onclick={() => toggle(it)}>{v}</button>
                {:else}
                  <label class="field" class:wide={it.ctl !== "num"} class:long={model.format === "nginx" || model.format === "compose"}><input {...inp} value={v} disabled={it.ro} inputmode={it.ctl === "num" ? "numeric" : undefined} aria-label={it.name} oninput={e => put(it, "value", e.currentTarget.value)} /></label>
                {/if}
              </div>
              {@render err(it.id)}
              {#if open === it.id}
                <div class="ed">
                  {#if it.ctl === "enum"}<div class="tags">{#each it.opts as o}<button type="button" class="tag xs clickable" class:accent={v === o} data-v={o} onclick={() => put(it, "value", o)}>{o}</button>{/each}</div>{/if}
                  {@render remove(it)}
                </div>
              {/if}
            </div>
          {/if}
{/snippet}

<div class="cfgform" id="cfgform" data-format={model ? model.format : ""}>
  {#if fail}
    <section class="card ccard"><div class="ares">{fail}</div></section>
  {/if}
  {#if model}
    {#each tops(model) as g, gi (g.id)}
      <section class="card ccard" class:hchg={g.chg} data-g={g.id} data-kind={g.kind}>
        <div class="card-h">
          <span class="ix">{ix(gi)}</span><h3 title={titleOf(g)}>{titleOf(g)}</h3>
          {#if g.kind === "block"}<button type="button" class="btn btn-ghost btn-sm" data-rm={g.id} disabled={busy} onclick={() => removeBlock(g)}>{t("fm.remove")}</button>{/if}
          <span class="m">{g.items.filter(i => i.kind !== "raw").length}</span>
        </div>
        {#each g.items as it (it.id)}{@render row(it)}{/each}
        {#each subs(model, g) as sg (sg.id)}
          {@const h = sg.head}
          <div class="sub" class:hchg={sg.chg} data-g={sg.id} data-kind="sub">
            <div class="shead" class:chg={h.chg || dirty(h)} class:bad={!!errOf(h.id)}>
              <code>{h.name}</code>
              <label class="field"><input {...inp} value={val(h, "path")} data-k="path" aria-label={h.name} oninput={e => put(h, "path", e.currentTarget.value)} /></label>
              <button type="button" class="btn btn-ghost btn-sm" data-rm={sg.id} disabled={busy} onclick={() => removeBlock(sg)}>{t("fm.remove")}</button>
            </div>
            {@render err(h.id)}
            {#each sg.items as it (it.id)}{@render row(it)}{/each}
            {@render adder(sg.id, listFor(sg))}
          </div>
        {/each}
        {@render adder(g.id, listFor(g))}
      </section>
    {/each}
    {#if model.blocks}
      <section class="card ccard" data-g="@">
        {@render adder("@", blockList())}
      </section>
    {/if}
  {:else if !fail}
    <section class="card ccard sk"></section>
  {/if}
</div>

<style>
  .ccard { padding: 12px 14px 8px; margin-bottom: 6px; }
  .ccard.sk { min-height: 240px; }
  .card-h { align-items: center; min-width: 0; }
  .card-h h3 { min-width: 0; overflow: hidden; text-overflow: ellipsis; }
  .card-h .btn { margin-left: auto; flex: none; }
  .card-h .btn + .m { margin-left: 0; }
  .crow { display: grid; grid-template-columns: 42px minmax(0, 1fr) auto; align-items: center; column-gap: 12px; min-height: 46px; position: relative; }
  .crow.sched { grid-template-columns: 42px minmax(0, 1fr); min-height: 54px; }
  .crow.chg::before { content: ""; position: absolute; left: -14px; top: 6px; bottom: 6px; width: 3px; background: var(--accent); }
  .crow.bad::before { content: ""; position: absolute; left: -14px; top: 6px; bottom: 6px; width: 3px; background: var(--down); }
  .crow.open { padding-bottom: 10px; }
  .nm { min-width: 0; text-align: left; background: none; border: 0; padding: 6px 0; font: inherit; color: inherit; cursor: pointer; }
  .nm b { display: block; font: 500 13px var(--font-mono); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .sched .nm b { font-size: 13.5px; font-weight: 600; font-family: inherit; }
  .nm small, .nm code { display: block; color: var(--ink-3); font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .nm code, .nm small.mono { font: 400 12px var(--font-mono); color: var(--ink-2); }
  .crow.off .nm, .crow.off .val { opacity: .45; }
  .val { min-width: 0; display: flex; justify-content: flex-end; }
  .val .seg button { padding: 5px 12px; font-size: 12.5px; }
  .val .field { height: 32px; width: 132px; }
  .val .field.wide { width: 176px; }
  .val .field.long { width: min(340px, 36vw); }
  .val .field input { font: 500 13px var(--font-mono); text-align: right; }
  .pick { height: 32px; max-width: 176px; padding: 0 10px; border: 0; background: var(--fill); font: 500 12.5px var(--font-mono); color: var(--ink); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; cursor: pointer; }
  .ed { grid-column: 2 / -1; display: grid; gap: 8px; padding-top: 4px; min-width: 0; }
  .ed.grid { grid-template-columns: repeat(3, minmax(0, 1fr)); }
  .ed.grid .arow { grid-column: 1 / -1; }
  .tags { display: flex; flex-wrap: wrap; gap: 4px; }
  .tags .tag { border: 0; font-family: inherit; }
  .five { display: grid; grid-template-columns: repeat(5, minmax(0, 1fr)); gap: 4px; }
  .five .field { padding: 0 6px; }
  .five input { text-align: center; }
  .lf { display: grid; gap: 3px; min-width: 0; font-size: 11px; color: var(--ink-3); }
  .lf > span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .lf .field { height: 34px; min-width: 0; }
  .lf input { font: 400 12.5px var(--font-mono); min-width: 0; }
  .lf.bad .field { box-shadow: inset 0 0 0 1px var(--down); }
  .lf em, .err { font-style: normal; color: var(--down); font-size: 11.5px; font-weight: 600; }
  .err { grid-column: 2 / -1; padding-bottom: 6px; }
  .arow { display: flex; gap: 6px; flex-wrap: wrap; }
  .raw { font: 400 12px/1.6 var(--font-mono); color: var(--ink-3); padding: 6px 0 6px 54px; white-space: pre-wrap; overflow-wrap: anywhere; }
  .addrow { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 40px; padding: 0; border: 0; background: none; font: inherit; font-weight: 600; color: var(--accent-ink); cursor: pointer; text-align: left; }
  .addrow span { width: 42px; text-align: center; font-size: 16px; }
  .addl { display: grid; gap: 2px; margin: 4px 0 6px 54px; }
  .ar { display: grid; text-align: left; padding: 8px 10px; border: 0; background: var(--fill); font: inherit; color: inherit; cursor: pointer; min-width: 0; }
  .ar:hover { background: var(--fill-strong); }
  .ar b { font-weight: 600; font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .ar small { color: var(--ink-3); font-size: 11.5px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .tform { display: grid; gap: 8px; margin: 6px 0 6px 54px; padding: 10px 12px; background: var(--fill); position: relative; min-width: 0; }
  .tform::before { content: ""; position: absolute; left: -68px; top: 6px; bottom: 6px; width: 3px; background: var(--accent); }
  .tform.bad::before { background: var(--down); }
  .tform .field { background: var(--surface); }
  .tform .tag { background: var(--surface); }
  .tform .tag.accent { background: var(--accent-soft); }
  .th { font-size: 13px; font-weight: 600; }
  .ares { font-weight: 600; color: var(--down); }
  .sub { margin: 6px 0 4px; padding: 8px 0 2px 12px; background: var(--fill); position: relative; min-width: 0; }
  .sub .tform, .sub .addl { background: var(--surface); }
  .shead { display: grid; grid-template-columns: auto minmax(0, 1fr) auto; align-items: center; gap: 10px; padding-right: 8px; position: relative; min-height: 40px; }
  .shead code { font: 600 12.5px var(--font-mono); color: var(--ink-2); }
  .shead .field { height: 32px; min-width: 0; background: var(--surface); }
  .shead input { font: 500 13px var(--font-mono); min-width: 0; }
  .shead.chg::before { content: ""; position: absolute; left: -12px; top: 6px; bottom: 6px; width: 3px; background: var(--accent); }
  .shead.bad::before { content: ""; position: absolute; left: -12px; top: 6px; bottom: 6px; width: 3px; background: var(--down); }
  .sub .crow { padding-right: 8px; }
  .sub .crow.chg::before, .sub .crow.bad::before { left: -12px; }
  .sub .addrow span { width: 42px; }
  .two { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: 8px; }
  .flags { display: flex; flex-wrap: wrap; gap: 6px 18px; }
  .flag { display: flex; align-items: center; gap: 8px; font-size: 12.5px; color: var(--ink-2); min-width: 0; }
  .crow.ro .nm, .crow.ro .val { opacity: .6; }
  .crow.ro .tg { opacity: .35; }
  button:disabled { opacity: .5; }
  @media (max-width: 700px) {
    .val .field { width: 96px; }
    .val .field.wide { width: 150px; }
    .val .field.long { width: 150px; }
    .pick { max-width: 150px; }
    .val .field input, .lf input, .five input, .shead input { font-size: 16px; }
    .shead .field { height: 40px; }
    .sub { padding-left: 8px; }
    .ed.grid { grid-template-columns: repeat(2, minmax(0, 1fr)); }
    .lf .field, .val .field { height: 40px; }
    .addl, .tform { margin-left: 0; }
    .tform::before { left: -14px; }
  }
</style>
