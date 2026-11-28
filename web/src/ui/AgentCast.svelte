<script>
  import { untrack } from "svelte";
  import Tags from "./Tags.svelte";
  import Icon from "./Icon.svelte";
  import Pick from "./Pick.svelte";
  import ChatLog from "./ChatLog.svelte";
  import AskCard from "./AskCard.svelte";
  import { askOf } from "../lib/agentcast.svelte.js";
  import { app } from "../lib/store.svelte.js";
  import { statusOf } from "../lib/alerts.svelte.js";
  import { agents, loadAgents } from "../lib/agents.svelte.js";
  import { commandText } from "../lib/agentchat.svelte.js";
  import { agentFor, again, batch, chatAgents, check, latest, launch, makeRow, shownChat, stopRow, stopRows } from "../lib/agentcast.svelte.js";
  import { launchCommand } from "../lib/launch.js";
  import { errText, fmt, t } from "../lib/i18n.svelte.js";
  import { isMobile } from "../lib/util.js";
  import { rise } from "./motion.js";

  let { onback, onrun } = $props();
  const I = $derived(fmt());
  const servers = $derived(app.vault.servers);
  const ready = s => !!app.live[s.id] && app.live[s.id].state === "live";
  const asked = new Set();
  let checking = $state(false);
  let open = $state(null);
  let now = $state(Date.now());

  $effect(() => {
    const live = servers.filter(ready).map(s => s.id);
    untrack(() => {
      for (const id of live) {
        if (asked.has(id)) continue;
        asked.add(id);
        loadAgents(id, true);
      }
    });
  });

  const found = s => {
    const cur = agents[s.id];
    return !!(cur && cur.report && cur.report.agents.every(a => a.checked));
  };
  const sub = s => {
    const L = app.live[s.id];
    if (!L || L.state === "closed") return t("cast.off");
    if (L.error) return errText(L.error, s);
    if (L.state !== "live") return t("app.connecting");
    const cur = agents[s.id];
    if (cur && cur.error && !chatAgents(s.id).length) return errText(cur.error, s);
    if (found(s) && !chatAgents(s.id).length) return t("acast.noagent");
    return "";
  };
  const pickable = s => ready(s) && chatAgents(s.id).length > 0;
  const picked = s => pickable(s) && batch.pick[s.id] !== false;
  const chosen = $derived(servers.filter(picked));
  const editing = $derived(batch.phase === "edit");
  const canSend = $derived(chosen.length > 0 && batch.text.trim().length > 0 && !checking);
  const running = $derived(batch.rows.some(r => r.state === "run" || r.state === "wait"));
  const finished = $derived(batch.rows.filter(r => r.state !== "run" && r.state !== "wait").length);
  const sending = $derived(batch.plan.filter(p => !p.error));

  const kinds = $derived.by(() => {
    const seen = new Map();
    for (const s of servers) if (ready(s)) for (const a of chatAgents(s.id)) if (!seen.has(a.id)) seen.set(a.id, a.name);
    return [...seen].map(([id, name]) => ({ id, name }));
  });
  const holders = id => servers.filter(s => pickable(s) && chatAgents(s.id).some(a => a.id === id));
  const tagOn = id => {
    const list = holders(id);
    return list.length > 0 && list.every(s => picked(s) && agentFor(s.id).id === id);
  };

  const setAll = on => {
    for (const s of servers) batch.pick[s.id] = on;
  };
  const toggle = s => pickable(s) && editing && (batch.pick[s.id] = !picked(s));
  const choose = (s, a) => {
    if (!editing) return;
    batch.agent[s.id] = a.id;
    batch.pick[s.id] = true;
  };
  const tag = id => {
    for (const s of holders(id)) {
      batch.agent[s.id] = id;
      batch.pick[s.id] = true;
    }
  };

  async function ask() {
    if (!canSend || !editing) return;
    batch.bad = "";
    checking = true;
    const dir = batch.dir.trim() || "~";
    const plan = await check(chosen.map(s => ({ server: s, agent: agentFor(s.id) })), dir);
    checking = false;
    if (plan.some(p => p.error === "bad_dir")) {
      batch.bad = t("acast.baddir");
      return;
    }
    batch.dir = dir;
    batch.plan = plan;
    batch.phase = "confirm";
  }

  function go() {
    const list = sending.map(makeRow);
    if (!list.length) return;
    open = null;
    launch(list, batch.text, batch.dir);
  }

  const cancel = () => ((batch.phase = "edit"), (batch.plan = []));
  const edit = () => ((batch.phase = "edit"), (batch.rows = []), (batch.plan = []), (open = null));
  const stopAll = () => stopRows(batch.rows);

  function reply() {
    const text = batch.reply;
    if (!text.trim() || running) return;
    batch.reply = "";
    open = null;
    again(text);
  }

  function key(e) {
    if (e.key === "Enter" && !e.shiftKey && !e.isComposing && !isMobile()) {
      e.preventDefault();
      reply();
    }
  }

  function terminal(r) {
    const cur = agents[r.id];
    const tmux = !!(cur && cur.report && cur.report.tmux);
    onrun(r.id, launchCommand(r.agent.path, tmux ? "orbit-" + r.agent.id : ""), r.agent.name);
  }

  $effect(() => {
    if (!running) return;
    now = Date.now();
    const id = setInterval(() => (now = Date.now()), 250);
    return () => clearInterval(id);
  });

  const msOf = r => (r.state === "run" ? Math.max(r.ms, now - r.t0, 0) : r.ms);
  const durOf = r => (r.state === "wait" || (!r.t0 && !r.ms) ? "" : t("cast.sec", { n: I.num(msOf(r) / 1000, 1) }));
  const dotOf = r => (r.state === "run" ? "live" : r.state === "done" ? "ok" : r.state === "failed" ? "down" : "idle");
  function stateOf(r) {
    if (r.state === "wait") return t("cast.wait");
    if (r.state === "run" && askOf(r)) return t("ask.wait");
    if (r.state === "run") return t("cast.running");
    if (r.state === "stopped") return t("ag.stopped");
    if (r.state === "done") return t("ag.done");
    const s = app.vault.servers.find(x => x.id === r.id);
    return r.reason || (r.code ? errText(r.code, s) : t("ag.err"));
  }
</script>

<div class="wrap cwrap" id="acast" in:rise>
  <header class="top">
    <button type="button" class="bkbtn" id="aback" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb">
      <div class="l1"><h1>{t("acast.title")}</h1></div>
      <div class="facts" id="afacts">{t("cast.picked", { n: chosen.length })}</div>
    </div>
  </header>
  <div class="cgrid">
    <section class="card ctargets" id="atargets">
      <div class="card-h">
        <h3>{t("t.servers")}</h3>
        {#if editing}
          <button type="button" class="btn btn-ghost btn-sm qb" id="aall" onclick={() => setAll(true)}>{t("lg.all")}</button>
          <button type="button" class="btn btn-ghost btn-sm qb" id="anone" onclick={() => setAll(false)}>{t("cast.none")}</button>
        {/if}
        <span class="m" id="acount">{chosen.length} / {servers.length}</span>
      </div>
      {#if editing && kinds.length}
        <div class="arow0"><Tags nid="atags" cls="atags" attr="agent" label={t("ag.agents")} tags={kinds.map(k => ({ k: k.id, label: k.name, n: holders(k.id).length }))} on={tagOn} onpick={tag} /></div>
      {/if}
      {#each servers as s (s.id)}
        {@const list = chatAgents(s.id)}
        {@const cur = agentFor(s.id)}
        <div class="trow" data-id={s.id} class:off={!pickable(s)}>
          <div class="lrow">
            <span class="n"><i class="dot {statusOf(s)}" style="margin-right:8px"></i>{s.name || s.host}{#if sub(s)}<i class="why">{sub(s)}</i>{/if}</span>
            {#if list.length}
              <label class="awho" class:dim={!picked(s)} class:one={list.length < 2}><span class="al">{cur ? cur.name : ""}</span><Pick cls="apick" bare label={t("ag.agents")} value={cur ? cur.id : ""} disabled={!editing || list.length < 2} options={list.map(a => ({ value: a.id, label: a.name, data: { agent: a.id }, on: !!(cur && cur.id === a.id) }))} onchange={v => choose(s, list.find(a => a.id === v))} />{#if list.length > 1}<Icon name="chevron" size={11} />{/if}</label>
            {:else if ready(s) && !sub(s)}
              <span class="awho skl"><i></i></span>
            {/if}
            <button type="button" class="tg" class:on={picked(s)} role="switch" aria-label={s.name || s.host} aria-checked={picked(s)} disabled={!pickable(s) || !editing} onclick={() => toggle(s)}><i></i></button>
          </div>
        </div>
      {/each}
    </section>

    <div class="cside">
      <section class="card" id="amsg">
        <div class="card-h"><h3>{t("acast.msg")}</h3></div>
        <div class="form">
          <textarea id="atext" rows="4" spellcheck="false" autocapitalize="off" autocorrect="off" autocomplete="off" aria-label={t("acast.msg")} disabled={!editing} bind:value={batch.text}></textarea>
          <label class="field" id="adirf"><Icon name="folder" size={14} /><input id="adir" autocomplete="off" autocapitalize="off" autocorrect="off" spellcheck="false" aria-label={t("ag.dir")} disabled={!editing} bind:value={batch.dir} oninput={() => (batch.bad = "")} /></label>
        </div>
        {#if batch.bad}<div class="err" id="abad">{batch.bad}</div>{/if}
        {#if editing}
          <div class="crow"><button type="button" class="btn btn-primary btn-sm" id="asend" disabled={!canSend} onclick={ask}>{t("ag.send")}<Icon name="send" size={13} sw={2} /></button></div>
        {/if}
        {#if batch.phase === "confirm"}
          <div class="abox" id="aconfirm">
            <code class="acmd" id="ashow">{batch.text}</code>
            {#each batch.plan as p (p.id)}
              <div class="cpair" data-id={p.id} class:bad={!!p.error}>
                <div class="who"><span class="tag xs">{p.name}</span><b>{p.agent.name}</b>{#if p.error}<i>{errText(p.error)}</i>{/if}</div>
                {#if p.argv}<code class="ccode">{commandText(p.argv)}</code>{/if}
              </div>
            {/each}
            <div class="arow">
              <button type="button" class="btn btn-sm btn-primary" id="ago" disabled={!sending.length} onclick={go}>{t("acast.sendto", { n: sending.length })}</button>
              <span class="btn-end"><button type="button" class="btn btn-sm btn-secondary" id="acancel" onclick={cancel}>{t("app.cancel")}</button></span>
            </div>
          </div>
        {/if}
      </section>

      {#if batch.rows.length}
        <section class="card" id="ares">
          <div class="card-h">
            <h3>{t("cast.results")}</h3>
            {#if running}
              <button type="button" class="btn btn-danger btn-sm" id="astop" onclick={stopAll}><Icon name="stop" size={13} />{t("cast.stop")}</button>
            {:else if batch.phase === "done"}
              <button type="button" class="btn btn-ghost btn-sm" id="aedit" onclick={edit}>{t("cast.edit")}</button>
            {/if}
            <span class="m">{finished} / {batch.rows.length}</span>
          </div>
          {#each batch.rows as r (r.id)}
            {@const said = latest(r)}
            <div class="rrow" data-id={r.id} data-state={r.state} data-agent={r.agent.id}>
              <div class="lrow rhead" class:down={r.state === "failed"}>
                <button type="button" class="rtog" aria-expanded={open === r.id} onclick={() => (open = open === r.id ? null : r.id)}>
                  <span class="n"><i class="dot {dotOf(r)}" style="margin-right:8px"></i>{r.name}<i class="ag">{r.agent.name}</i><i class="st">{stateOf(r)}</i></span>
                </button>
                <span class="v">{durOf(r)}</span>
                {#if r.state === "run" || r.state === "wait"}<button type="button" class="btn btn-danger btn-sm rstop" data-stop={r.id} onclick={() => stopRow(r)}>{t("ag.stop")}</button>{/if}
              </div>
              {#if open === r.id && shownChat(r)}
                <div class="chat cfull"><ChatLog c={shownChat(r)} agent={r.agent} onterm={() => terminal(r)} /></div>
              {:else if askOf(r)}
                <div class="chat cfull"><AskCard item={askOf(r)} c={shownChat(r)} /></div>
              {:else if said}
                <p class="said">{said}</p>
              {/if}
            </div>
          {/each}
          {#if batch.phase === "done"}
            <div class="composer areply">
              <textarea id="areply" rows="2" spellcheck="false" autocapitalize="off" autocorrect="off" autocomplete="off" placeholder={t("acast.reply", { n: batch.rows.length })} bind:value={batch.reply} onkeydown={key}></textarea>
              <div class="bar"><span style="flex:1"></span><button type="button" class="btn btn-primary btn-sm" id="areplygo" disabled={!batch.reply.trim()} onclick={reply}>{t("ag.send")}<Icon name="send" size={13} sw={2} /></button></div>
            </div>
          {/if}
        </section>
      {/if}
    </div>
  </div>
</div>

<style>
  .cwrap { max-width: 1360px; }
  .cgrid { display: grid; grid-template-columns: minmax(0, 2fr) minmax(0, 3fr); gap: 6px; align-items: start; }
  .cside { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; min-width: 0; }
  .card-h .btn-sm { height: 24px; padding: 0 8px; font-size: 12px; }
  .card-h :global(svg) { margin-right: 6px; }
  .card-h .qb { margin-left: auto; }
  .card-h .qb + .qb { margin-left: 0; }
  .card-h .qb ~ .m { margin-left: 6px; }
  .arow0 { margin: 2px 0 10px; min-width: 0; }
  .arow0 :global(.tagrow) { margin: 0; }
  .trow { min-width: 0; padding-bottom: 4px; }
  .trow.off .n { color: var(--ink-3); }
  .trow .tg:disabled { opacity: 0.4; cursor: default; }
  .trow .lrow .n i { margin-left: 8px; }
  .awho { position: relative; display: inline-flex; align-items: center; gap: 3px; flex: none; max-width: 46%; min-width: 0; color: var(--ink-2); font-size: 12px; }
  .awho .al { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .awho:focus-within .al { color: var(--ink); }
  .awho :global(svg) { flex: none; transform: rotate(90deg); color: var(--ink-3); pointer-events: none; }
  .awho.dim { opacity: 0.45; }
  .awho :global(.apick) { position: absolute; inset: -6px 0; width: 100%; height: calc(100% + 12px); opacity: 0; appearance: none; -webkit-appearance: none; border: 0; font-size: 16px; cursor: pointer; }
  .awho :global(.apick:disabled) { opacity: 0; cursor: default; pointer-events: none; }
  .awho.skl { width: 72px; }
  .awho.skl i { display: block; width: 100%; height: 10px; background: var(--fill-strong); animation: sk-pulse 1500ms ease-in-out infinite; }
  .form textarea { height: 120px; min-height: 64px; }
  .crow { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 10px; }
  #asend { margin-left: auto; }
  #asend :global(svg) { margin: 0 0 0 6px; }
  .err { margin-top: 6px; }
  .abox { margin-top: 10px; padding: 10px 12px; background: var(--fill); }
  .acmd, .ccode { display: block; font: 500 12px/1.5 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; }
  .acmd { color: var(--ink); max-height: 240px; overflow: auto; margin-bottom: 10px; }
  .ccode { color: var(--ink-3); margin-top: 2px; }
  .cpair { display: grid; grid-template-columns: minmax(0, 1fr); gap: 2px; margin-bottom: 8px; min-width: 0; }
  .cpair .who { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-width: 0; }
  .cpair .who b { font-weight: 500; }
  .cpair .who i { font-style: normal; color: var(--down); font-size: var(--text-label); }
  .cpair.bad b { color: var(--ink-3); }
  .arow { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; margin-top: 10px; }
  .rrow { min-width: 0; padding-bottom: 4px; }
  .rhead { min-width: 0; }
  .rtog { flex: 1; min-width: 0; display: flex; text-align: left; font: inherit; color: inherit; background: none; padding: 0; cursor: pointer; }
  .rtog .n { flex: 1; }
  .rhead .v { width: auto; min-width: 56px; }
  .rhead.down .n i.st { color: var(--down); }
  .rstop { flex: none; height: 24px; padding: 0 8px; font-size: 12px; }
  .said { margin: 0 0 6px 16px; font-size: 12.5px; line-height: 1.55; color: var(--ink-2); white-space: pre-wrap; overflow-wrap: anywhere; display: -webkit-box; -webkit-line-clamp: 4; line-clamp: 4; -webkit-box-orient: vertical; overflow: hidden; }
  .cfull { margin: 4px 0 8px; padding: 6px; background: var(--bg); }
  .areply { margin-top: 8px; padding: 10px 12px; background: var(--fill); }
  @media (max-width: 900px) {
    .cgrid { grid-template-columns: minmax(0, 1fr); }
  }
  @media (max-width: 700px) {
    .cwrap { padding: 0 10px calc(28px + env(safe-area-inset-bottom, 0px)); }
    .cwrap .top { padding-left: 6px; padding-right: 6px; }
    .form textarea { font-size: 16px; }
    .card-h .btn-sm { height: 30px; }
    .crow .btn, .arow .btn { height: 38px; }
    .awho { font-size: 12.5px; }
    .cfull { padding: 4px 0; }
  }
</style>
