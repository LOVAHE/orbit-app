<script>
  import { onMount, tick, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import ChatLog from "./ChatLog.svelte";
  import { rise } from "./motion.js";
  import { chatOf, chats, commandText, convList, forget, fresh, hasModels, modelChoices, modelOf, preview, refreshList, restore, send, setDir, setModel, stop, switchTo } from "../lib/agentchat.svelte.js";
  import { launchCommand } from "../lib/launch.js";
  import { agents } from "../lib/agents.svelte.js";
  import { fmt, t } from "../lib/i18n.svelte.js";
  import { isMobile } from "../lib/util.js";
  import { dirHints, tidyDir } from "../lib/dirhints.js";
  import { onBack } from "../lib/shell.js";

  let { server, agent, onback, onrun } = $props();
  const I = $derived(fmt());
  const ck = untrack(() => chatOf(server, agent).key);
  const c = $derived(chats[ck]);
  let draft = $state("");
  let dir = $state("");
  let dock = $state();
  let listing = $state(false);
  $effect(() => {
    if (listing) return onBack(() => (listing = false));
  });
  let looking = $state(false);
  let model = $state(untrack(() => modelOf(server, agent)));
  let bump = $state(0);
  const choices = $derived((bump, modelChoices(server, agent)));
  let naming = $state(false);
  let named = $state("");
  const rows = $derived(convList(server, agent));
  let hints = $state([]);
  let hinting = $state(false);
  let at = $state(-1);
  let asked = 0;
  let wait = 0;
  let stick = $state(true);
  let chat = $state();
  const shown = $derived(model ? (choices.find(m => m.id === model) || { name: model }).name : t("ag.modeldef"));

  function hint() {
    clearTimeout(wait);
    const mine = ++asked;
    wait = setTimeout(async () => {
      const got = await dirHints(server, dir);
      if (mine !== asked) return;
      hints = got.length === 1 && got[0].path === dir ? [] : got;
      at = -1;
    }, 160);
  }

  function take(h) {
    dir = h.path + "/";
    hint();
    document.getElementById("acdir")?.focus();
  }

  function keep() {
    const v = tidyDir(dir);
    dir = v;
    setDir(server, agent, c, v);
  }

  function dirKey(e) {
    if (!hinting || !hints.length || e.isComposing) return;
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      at = (at + (e.key === "ArrowDown" ? 1 : hints.length - 1) + (at < 0 && e.key === "ArrowUp" ? 1 : 0)) % hints.length;
    } else if (e.key === "Tab" && !e.shiftKey) {
      e.preventDefault();
      take(hints[Math.max(0, at)]);
    } else if (e.key === "Enter" && at >= 0) {
      e.preventDefault();
      take(hints[at]);
    } else if (e.key === "Escape") hints = [];
  }

  function leaveDir() {
    setTimeout(() => (hinting = false), 150);
  }

  function when(at) {
    if (!at) return "";
    const m = Math.floor((Date.now() - at) / 60000);
    if (m < 60) return t("ago.min", { n: Math.max(1, m) });
    if (m < 1440) return t("ago.h", { n: Math.floor(m / 60) });
    return new Date(at).toLocaleDateString(I.lang, { month: "short", day: "numeric" });
  }

  async function list() {
    listing = !listing;
    if (!listing) return;
    looking = true;
    await refreshList(server, agent);
    looking = false;
  }

  function pick(r) {
    const next = switchTo(server, agent, r);
    dir = next.dir;
    listing = false;
    tick().then(() => scrollTo(0, document.documentElement.scrollHeight));
  }

  function fresher() {
    if (c.session || c.items.length || c.running) fresh(server, agent, c);
    listing = false;
  }

  function drop(r, e) {
    e.stopPropagation();
    forget(server, agent, r);
  }

  function choose(e) {
    const v = e.target.value;
    if (v === "+") {
      e.target.value = model;
      named = "";
      naming = true;
      tick().then(() => document.getElementById("acmodelin")?.focus());
      return;
    }
    setModel(server, agent, v);
    model = v;
  }

  function name() {
    if (!naming) return;
    naming = false;
    const v = named.trim();
    if (!v || !setModel(server, agent, v)) return;
    model = v;
    bump++;
  }

  function nameKey(e) {
    if (e.key === "Enter" && !e.isComposing) {
      e.preventDefault();
      name();
    } else if (e.key === "Escape") naming = false;
  }

  dir = untrack(() => c.dir);

  $effect(() => {
    c.dir;
    c.session;
    model;
    const id = setTimeout(() => preview(server, agent, c), 250);
    return () => clearTimeout(id);
  });

  const atEnd = () => innerHeight + scrollY >= document.documentElement.scrollHeight - 80;
  const toEnd = () => scrollTo(0, document.documentElement.scrollHeight);

  async function follow() {
    const near = stick || atEnd();
    await tick();
    if (near) toEnd();
  }

  function latest() {
    stick = true;
    scrollTo({ top: document.documentElement.scrollHeight, behavior: window.OrbitMotion && window.OrbitMotion.prefersReducedMotion() ? "auto" : "smooth" });
  }

  function scrolled() {
    stick = atEnd();
  }

  $effect(() => {
    if (!chat) return;
    const ro = new ResizeObserver(() => {
      if (c.running && stick) toEnd();
    });
    ro.observe(chat);
    return () => ro.disconnect();
  });

  $effect(() => {
    c.items.length;
    const tail = c.items[c.items.length - 1];
    tail && tail.text;
    tail && tail.output;
    untrack(follow);
  });

  async function go() {
    const text = draft;
    if (!text.trim() || c.running) return;
    if (tidyDir(dir) !== c.dir) keep();
    draft = "";
    stick = true;
    await tick();
    toEnd();
    send(server, agent, c, text);
  }

  function key(e) {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && !isMobile()) {
      e.preventDefault();
      go();
    }
  }

  function terminal() {
    const r = agents[server.id] && agents[server.id].report;
    onrun(launchCommand(agent.path, r && r.tmux ? "orbit-" + agent.id : ""), agent.name);
  }

  function place() {
    if (!dock) return;
    const vv = window.visualViewport;
    dock.style.bottom = vv && isMobile() ? Math.max(0, innerHeight - vv.height - vv.offsetTop) + "px" : "";
  }

  onMount(() => {
    const vv = window.visualViewport;
    place();
    if (vv) {
      vv.addEventListener("resize", place);
      vv.addEventListener("scroll", place);
    }
    addEventListener("resize", place);
    addEventListener("scroll", scrolled, { passive: true });
    toEnd();
    restore(server, agent, c);
    return () => {
      if (vv) {
        vv.removeEventListener("resize", place);
        vv.removeEventListener("scroll", place);
      }
      removeEventListener("resize", place);
      removeEventListener("scroll", scrolled);
    };
  });
</script>

<div class="wrap acwrap" id="acwrap" in:rise>
  <header class="top">
    <button type="button" class="bkbtn" id="acback" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb">
      <div class="l1"><i class="dot {c.running ? 'ok' : 'idle'}"></i><h1>{agent.name}<span>{agent.version || ""}</span></h1></div>
      <div class="facts"><span>{server.name || server.host}</span></div>
    </div>
    <div class="tools">
      {#if c.session || c.items.length || c.running}<button type="button" class="ib" id="acnew" aria-label={t("ag.newconv")} title={t("ag.newconv")} onclick={fresher}><Icon name="plus" size={16} /></button>{/if}
      <button type="button" class="ib" id="acterm" aria-label={t("ag.openterm")} title={t("ag.openterm")} onclick={terminal}><Icon name="terminal" size={16} /></button>
    </div>
    <button type="button" class="swch" id="aclist" aria-expanded={listing} onclick={list}>
      <span class="n">{c.title || t("ag.newconv")}</span><Icon name="chevron" size={14} />
    </button>
  </header>
  <main class="chat" id="acchat" bind:this={chat}>
    {#if c.session && !c.items.length && c.src === "none"}<div class="card nolog" id="acnolog"><div class="lrow note">{t("ag.nolog")}</div></div>{/if}
    <ChatLog {c} {agent} onterm={terminal} onsignin={onrun} />
  </main>
  <div class="dock" bind:this={dock}>
    {#if !stick && c.items.length}<button type="button" class="latest" id="aclatest" onclick={latest}><Icon name="arrowDown" size={13} />{t("acv.latest")}{#if c.running}<i></i>{/if}</button>{/if}
    <div class="composer">
      <textarea id="acin" bind:value={draft} rows="2" placeholder={t("ag.input", { agent: agent.name })} onkeydown={key}></textarea>
      <div class="bar">
        {#if hinting && hints.length && !c.running}
          <div class="hints" id="achints" role="listbox">
            {#each hints as h, i (h.path)}<button type="button" role="option" aria-selected={i === at} class:on={i === at} onpointerdown={e => e.preventDefault()} onclick={() => take(h)}><Icon name="folder" size={13} /><span>{h.name}</span></button>{/each}
          </div>
        {/if}
        <label class="opt dirf" id="acdirf"><Icon name="folder" size={13} /><input id="acdir" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" aria-label={t("ag.dir")} bind:value={dir} disabled={c.running} role="combobox" aria-expanded={hinting && hints.length > 0} aria-controls="achints" oninput={hint} onfocus={() => { hinting = true; hint(); }} onblur={leaveDir} onkeydown={dirKey} onchange={keep} /></label>
        {#if hasModels(agent, server)}
          {#if naming}
            <label class="opt"><input id="acmodelin" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" aria-label={t("ag.model")} placeholder={t("ag.modelname")} bind:value={named} onkeydown={nameKey} onblur={name} /></label>
          {:else}
            <label class="opt sel"><span class="sz">{shown}</span><select id="acmodel" aria-label={t("ag.model")} value={model} disabled={c.running} onchange={choose}>
              <option value="">{t("ag.modeldef")}</option>
              {#each choices as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
              {#if model && !choices.some(m => m.id === model)}<option value={model}>{model}</option>{/if}
              <option value="+">{t("ag.modelother")}</option>
            </select><Icon name="chevron" size={12} /></label>
          {/if}
        {/if}
        <span class="sp"></span>
        {#if c.running}
          <button type="button" class="btn btn-danger btn-sm" id="acstop" onclick={() => stop(c)}><Icon name="stop" size={13} sw={2} />{t("ag.stop")}</button>
        {:else}
          <button type="button" class="btn btn-primary btn-sm" id="acsend" disabled={!draft.trim()} onclick={go}>{t("ag.send")}<Icon name="send" size={13} sw={2} /></button>
        {/if}
      </div>
    </div>
  </div>
</div>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" class:open={listing} id="acsheet" onclick={e => e.target === e.currentTarget && (listing = false)}>
  <div class="panel">
    {#if listing}
      <section class="convs" id="acconvs">
        <div class="card-h"><h3>{t("ag.convs")}</h3><span class="m" class:m-busy={looking}>{rows.length || ""}</span></div>
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="lrow pick" id="acfresh" onclick={fresher}><Icon name="plus" size={14} /><span class="n">{t("ag.newconv")}</span></div>
        {#each rows as r (r.id || r.conv)}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div class="lrow pick crow" class:cur={r.current} data-id={r.id} onclick={() => pick(r)}>
            <i class="dot {r.running ? 'ok' : 'idle'}"></i>
            <span class="n">{r.title || t("ag.untitled")}</span>
            <span class="v2">{when(r.at)}</span>
            {#if r.id && !r.running}<button type="button" class="rm" aria-label={t("ag.forget")} onclick={e => drop(r, e)}><Icon name="trash" size={14} /></button>{:else}<span class="rm"></span>{/if}
          </div>
        {/each}
      </section>
    {/if}
    <section class="about">
      {#if c.session}<div class="kvrow"><span>{t("ag.session")}</span><span id="acsid">{c.session}</span></div>{/if}
      {#if c.tokens != null}<div class="kvrow"><span>{t("ag.usage")}</span><span>{t("ag.tokens", { n: I.num(c.tokens) })}</span></div>{/if}
      {#if c.argv}<code class="cmdl" id="accmd">{commandText(c.argv)}</code>{/if}
    </section>
  </div>
</div>

<style>
  .acwrap { max-width: 960px; padding-bottom: 170px; }
  .idb h1 { text-transform: none; overflow: hidden; text-overflow: ellipsis; }
  .idb h1 span { color: var(--ink-3); font-size: 12.5px; letter-spacing: 0; margin-left: 8px; }
  .idb .facts span { display: block; }
  .tools { display: flex; gap: 6px; flex: none; order: 3; }
  .ib { width: 34px; height: 34px; display: grid; place-items: center; background: var(--fill); color: var(--ink-2); cursor: pointer; flex: none; }
  .ib:hover, .ib:active { background: var(--fill-strong); color: var(--ink); }
  .swch { order: 2; flex: 0 1 340px; min-width: 0; height: 34px; padding: 0 10px 0 12px; display: flex; align-items: center; gap: 8px; background: var(--surface); color: var(--ink); cursor: pointer; text-align: left; font-size: 13px; }
  .swch .n { flex: 1; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .swch :global(svg) { flex: none; color: var(--ink-3); transform: rotate(90deg); }
  .swch[aria-expanded="true"] :global(svg) { transform: rotate(-90deg); }
  .chat { min-width: 0; align-content: start; }
  .nolog { padding-top: 10px; padding-bottom: 10px; }
  .dock { position: fixed; left: 0; right: 0; bottom: 0; z-index: 20; padding: 6px 24px 16px; background: var(--bg); }
  .dock .composer { max-width: 912px; margin: 0 auto; }
  .composer textarea { height: auto; min-height: 42px; max-height: 30vh; }
  .bar { position: relative; }
  .bar .sp { flex: 1; }
  .hints { position: absolute; left: 0; bottom: calc(100% + 6px); z-index: 5; width: 320px; max-width: 100%; max-height: 46vh; overflow-y: auto; overscroll-behavior: contain; background: var(--surface); box-shadow: var(--shadow); padding: 4px; display: grid; }
  .hints button { display: flex; align-items: center; gap: 8px; min-height: 34px; padding: 0 10px; text-align: left; color: var(--ink); font: 400 12.5px var(--font-mono); cursor: pointer; min-width: 0; }
  .hints button span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .hints button :global(svg) { flex: none; color: var(--ink-3); }
  .hints button:hover, .hints button.on { background: var(--fill); }
  .opt { display: flex; align-items: center; gap: 6px; height: 30px; padding: 0 9px; background: var(--fill); color: var(--ink-2); min-width: 0; flex: 0 1 190px; position: relative; }
  .opt:focus-within { box-shadow: var(--focus); }
  .opt :global(svg) { flex: none; color: var(--ink-3); }
  .opt input, .opt select { border: 0; outline: 0; background: none; font: 400 12.5px var(--font-ui); color: var(--ink); width: 100%; min-width: 0; }
  .opt select { appearance: none; -webkit-appearance: none; cursor: pointer; text-overflow: ellipsis; padding-right: 2px; }
  .opt.dirf { flex: 1 1 0; min-width: 88px; max-width: 320px; }
  .opt.sel { flex: 0 1 auto; max-width: 280px; }
  .opt.sel .sz { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; font: 400 12.5px var(--font-ui); color: var(--ink); }
  .opt.sel select { position: absolute; inset: 0; width: 100%; height: 100%; opacity: 0; }
  .opt.sel select option { color: var(--ink); background: var(--surface); }
  .latest { position: absolute; left: 50%; bottom: calc(100% + 8px); transform: translateX(-50%); display: inline-flex; align-items: center; gap: 7px; height: 32px; padding: 0 14px; background: var(--glass); backdrop-filter: blur(18px) saturate(180%); -webkit-backdrop-filter: blur(18px) saturate(180%); box-shadow: var(--shadow); color: var(--ink); font: 500 12px var(--font-ui); cursor: pointer; animation: latest-in var(--dur) var(--ease); }
  .latest i { width: 6px; height: 6px; background: var(--accent); }
  @keyframes latest-in { from { opacity: 0; transform: translate(-50%, 6px); } to { opacity: 1; transform: translate(-50%, 0); } }
  :global(html[data-motion="reduce"]) .latest { animation: none; }
  .opt.sel :global(svg) { transform: rotate(90deg); pointer-events: none; }
  .opt:has(:disabled) { opacity: .55; }
  .convs .card-h { padding-bottom: 6px; }
  .convs .lrow { min-height: 42px; }
  .crow .v2 { width: auto; }
  .crow.cur .n { color: var(--accent); font-weight: 600; }
  .crow .dot { flex: none; }
  .rm { width: 34px; height: 34px; flex: none; display: inline-grid; place-items: center; color: var(--ink-3); cursor: pointer; opacity: .6; }
  .rm:hover, .rm:active { opacity: 1; background: var(--fill); }
  .about { display: grid; gap: 2px; }
  .about:not(:empty) { margin-top: 12px; }
  .kvrow { display: flex; justify-content: space-between; gap: 12px; min-height: 27px; align-items: center; min-width: 0; font-size: var(--text-label); }
  .kvrow span:first-child { color: var(--ink-3); flex: none; }
  .kvrow span:last-child { color: var(--ink-2); text-align: right; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .cmdl { display: block; padding: 7px 9px; background: var(--fill); font: 400 11.5px/1.5 var(--font-mono); color: var(--ink-2); overflow-wrap: anywhere; }
  #acsheet { align-items: center; justify-content: center; }
  #acsheet .panel { max-width: 520px; }
  @media (max-width: 700px) {
    .acwrap { padding: 0 0 170px; }
    .chat { padding: 0 10px; }
    .tools { order: 2; }
    .ib { width: 38px; height: 38px; }
    .swch { order: 3; flex: 1 0 100%; height: 42px; font-size: 14px; }
    .dock { padding: 6px 10px calc(10px + env(safe-area-inset-bottom)); }
    .bar .sp { display: none; }
    .hints { width: auto; right: 0; }
    .hints button { min-height: 42px; font-size: 14px; }
    .opt { height: 36px; }
    .opt.dirf { flex: 1 1 0; min-width: 76px; max-width: none; }
    .opt.sel { flex: 0 1 auto; max-width: 62%; }
    .opt input, .opt select, .opt.sel .sz { font-size: 16px; }
    .latest { height: 36px; }
    #acsheet { align-items: flex-end; }
    #acsheet .panel { max-width: none; padding-bottom: calc(20px + env(safe-area-inset-bottom)); }
  }
</style>
