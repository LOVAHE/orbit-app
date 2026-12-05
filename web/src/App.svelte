<script>
  import Overview from "./ui/Overview.svelte";
  import Servers from "./ui/Servers.svelte";
  import Detail from "./ui/Detail.svelte";
  import Term from "./ui/Term.svelte";
  import TermKit from "./ui/TermKit.svelte";
  import { kit } from "./lib/termkit.svelte.js";
  import Files from "./ui/Files.svelte";
  import More from "./ui/More.svelte";
  import Globe from "./ui/Globe.svelte";
  import ServerForm from "./ui/ServerForm.svelte";
  import Settings from "./ui/Settings.svelte";
  import AlertsLog from "./ui/AlertsLog.svelte";
  import Agents from "./ui/Agents.svelte";
  import AgentChat from "./ui/AgentChat.svelte";
  import ToolList from "./ui/ToolList.svelte";
  import Broadcast from "./ui/Broadcast.svelte";
  import AgentCast from "./ui/AgentCast.svelte";
  import CfgEdit from "./ui/CfgEdit.svelte";
  import Icon from "./ui/Icon.svelte";
  import { tick } from "svelte";
  import { geo } from "./lib/geo.svelte.js";
  import { handOver, recordSoon } from "./lib/skeleton.js";
  import { app, serverById } from "./lib/store.svelte.js";
  import { connect } from "./lib/conn.js";
  import { Gate, GateLang, Monitor, Plan, leftTerminal, planRoute } from "#mode";
  import { setBack } from "./lib/shell.js";
  import { cityNames } from "./lib/place.js";
  import { t } from "./lib/i18n.svelte.js";
  import { castView, setCastOpener } from "./lib/cast.svelte.js";
  import { setTermOpener } from "./lib/acts.svelte.js";
  import { setAgentCastOpener } from "./lib/agentcast.svelte.js";
  import { dropChatOrphans } from "./lib/agentchat.svelte.js";
  import { openEditor, registerVisual, setEditOpener } from "./lib/cfgedit.svelte.js";
  import CfgForm from "./ui/CfgForm.svelte";
  import { followSheet } from "./lib/anchor.js";
  import { openCast } from "./lib/cast.svelte.js";
  import { openAgentCast } from "./lib/agentcast.svelte.js";
  import { wide } from "./lib/wide.svelte.js";

  const TABS = [["overview", "t.overview"], ["servers", "t.servers"], ["alerts", "t.alerts"]];
  let last = $state(null);
  const view = $derived(app.view);
  $effect(() => {
    document.documentElement.setAttribute("data-at", view.name + (view.kind ? ":" + view.kind : ""));
  });
  const current = $derived(view.id ? serverById(view.id) : null);
  const inList = $derived(view.name !== "plan" && view.name !== "cast" && view.name !== "agentcast" && (view.name === "list" || !current));
  const tab = $derived(app.unlocked ? app.tab : "overview");
  let wantCities = $state(false);
  const cities = $derived(wantCities && geo.ready ? cityNames() : []);

  $effect(() => {
    if (view.name === "detail" || (app.sheet && app.sheet.kind === "server")) wantCities = true;
  });

  const booted = $derived(!!app.me);

  $effect(() => {
    if (!booted) return;
    handOver();
  });

  $effect(() => {
    if (!app.me) return;
    view.name;
    view.id;
    app.tab;
    app.sheet;
    app.vault.servers.length;
    Object.values(app.live).map(l => l.state).join();
    recordSoon(1500);
  });

  $effect(() => {
    if (app.unlocked && app.vault.servers.length >= 0) setTimeout(dropChatOrphans, 3000);
  });
  $effect(() => {
    if (app.sheet) {
      last = app.sheet;
      return;
    }
    const id = setTimeout(() => (last = null), 280);
    return () => clearTimeout(id);
  });

  let kept = 0;
  const scrolled = () => Math.max(document.body.scrollTop, document.documentElement.scrollTop, scrollY);

  async function toTop(y) {
    await tick();
    scrollTo(0, y);
    document.body.scrollTop = y;
    document.documentElement.scrollTop = y;
  }

  function go(next, fromEl) {
    const back = next.name === "list";
    const prev = view.id;
    const inner = ["more", "term", "files"];
    const keep = view.name === "detail" && inner.includes(next.name) ? scrolled() : null;
    const restore = next.name === "detail" && inner.includes(view.name) && view.id === next.id ? kept : 0;
    const run = async () => {
      app.selected = null;
      app.view = { range: 0, id: null, ...next };
      if (keep != null) kept = keep;
      await toTop(restore);
    };
    const reduced = window.OrbitMotion.prefersReducedMotion();
    if (!document.startViewTransition || reduced) return run();
    document.documentElement.dataset.nav = back ? "back" : "forward";
    if (fromEl) fromEl.classList.add("vt-title");
    const done = () => {
      delete document.documentElement.dataset.nav;
      document.querySelectorAll("#ovv .vt-title").forEach(e => e.classList.remove("vt-title"));
    };
    try {
      let ran = false;
      const update = async () => {
        if (ran) return;
        ran = true;
        await run();
        if (back && prev) {
          const h = document.querySelector(`.srv[data-id="${prev}"] h3`);
          if (h) h.classList.add("vt-title");
        }
      };
      const moving = document.startViewTransition(update);
      const guard = setTimeout(() => {
        update();
        try {
          moving.skipTransition();
        } catch (e) {}
      }, 1200);
      const end = () => {
        clearTimeout(guard);
        done();
      };
      moving.finished.then(end, end);
    } catch (e) {
      run();
      done();
    }
  }

  function setTab(next) {
    app.selected = null;
    app.tab = next;
    toTop(0);
  }

  function search(e) {
    app.query = e.target.value;
    if (app.query && app.tab !== "servers") app.tab = "servers";
  }

  const close = () => (app.sheet = null);
  $effect(() => followSheet(!!app.sheet, close));
  const plan = planRoute ? planRoute(go, () => view, close) : null;
  const toPlan = plan ? plan.open : null;
  $effect(() => {
    if (app.unlocked && plan) plan.follow();
  });
  setBack(() => {
    if (app.sheet) {
      close();
      return true;
    }
    if (inList || !app.unlocked) return false;
    const b = document.querySelector("#dvv .bkbtn");
    if (!b) return false;
    b.click();
    return true;
  });
  const add = () => (app.sheet = { kind: "server" });
  const openServer = (id, el) => go({ name: "detail", id }, el);
  setCastOpener(input => go(castView(input, { name: view.name, id: view.id, kind: view.kind })));
  setTermOpener((id, command, title) => go({ name: "term", id, command, title, fresh: true }));
  setAgentCastOpener(() => go({ name: "agentcast", from: { name: view.name, id: view.id, kind: view.kind } }));
  registerVisual({ test: (path, text, target) => !!(target && target.form), component: CfgForm });
  setEditOpener((id, path) => go({ name: "cfgedit", id, path, from: { name: view.name, id: view.id, kind: view.kind, at: view.at } }));
</script>

<div id="ovv" hidden={!inList || !app.me} class:tabbed={app.unlocked}>
  <div class="ovwrap">
    <header class="ovtop">
      <span class="wordmark"><span class="mark"></span>Orbit</span>
      {#if app.unlocked}
        <nav class="nav only-d" id="nav">{#each TABS as [k, label]}<button type="button" data-tab={k} class:on={tab === k} onclick={() => setTab(k)}>{t(label)}</button>{/each}</nav>
      {/if}
      <span class="sp"></span>
      <div class="topr" id="topr">
        {#if app.unlocked}
          <label class="field only-d" id="search"><Icon name="search" size={14} /><input autocomplete="off" spellcheck="false" placeholder={t("search")} value={app.query} oninput={search} /></label>
          {#if tab === "servers" && wide.on && app.vault.servers.length}<button type="button" class="btn btn-line btn-sm" id="acastgo" onclick={openAgentCast}><Icon name="spark" size={14} /><span>{t("acast.title")}</span></button>{/if}
          {#if tab === "servers" && wide.on && app.vault.servers.length}<button type="button" class="btn btn-line btn-sm" id="cast" onclick={() => openCast({ title: "", targets: [] })}><Icon name="send" size={14} /><span>{t("cast.title")}</span></button>{/if}
          <button type="button" class="btn btn-line btn-sm" id="add" onclick={add}><Icon name="plus" size={14} sw={2.2} /><span>{t("add")}</span></button>
          <button type="button" class="btn btn-secondary btn-sm" id="prefs" aria-label={t("app.settings")} onclick={() => (app.sheet = { kind: "settings" })}><Icon name="gear" size={15} /></button>
        {:else if app.me && GateLang}
          <GateLang />
        {/if}
      </div>
    </header>

    <div class="ov" hidden={tab !== "overview"}>
      <div class="ovl" id="left">
        {#if app.unlocked}
          <Overview onopen={openServer} onadd={add} />
        {:else if app.me && Gate}
          <Gate />
        {/if}
      </div>
      <Globe paused={!inList || tab !== "overview"} onpick={openServer} onshell={id => go({ name: "term", id })} />
    </div>

    {#if app.unlocked && tab === "servers"}
      <Servers onopen={openServer} onadd={add} />
    {:else if app.unlocked && tab === "alerts"}
      <section class="apage" id="apage"><AlertsLog /></section>
    {/if}
  </div>

  {#if app.unlocked}
    <nav class="tab-text only-m" id="tab" style="--i:{TABS.findIndex(([k]) => k === tab)};--n:{TABS.length}">{#each TABS as [k, label]}<button type="button" data-tab={k} class:on={tab === k} onclick={() => setTab(k)}>{t(label)}</button>{/each}</nav>
  {/if}
</div>

<div id="dvv" hidden={inList}>
  {#if app.unlocked && view.name === "plan" && Plan}
    <Plan onback={plan.back} />
  {:else if app.unlocked && view.name === "cast"}
    <Broadcast input={view.cast} onback={() => go(view.from && view.from.name !== "cast" ? view.from : { name: "list" })} />
  {:else if app.unlocked && view.name === "agentcast"}
    <AgentCast onback={() => go(view.from && view.from.name !== "agentcast" ? view.from : { name: "list" })} onrun={(id, command, title) => go({ name: "term", id, command, title })} />
  {:else if app.unlocked && current && view.name === "detail"}
    {#key current.id}
      <Detail server={current} onback={() => go({ name: "list" })} onedit={() => (app.sheet = { kind: "server", id: current.id })} onshell={() => go({ name: "term", id: current.id })} onfiles={() => go({ name: "files", id: current.id })} onmore={kind => go({ name: "more", id: current.id, kind })} ontools={() => (app.sheet = { kind: "tools", id: current.id })} onagent={() => (app.sheet = { kind: "agents", id: current.id })} />
    {/key}
  {:else if app.unlocked && current && view.name === "term"}
    <Term server={current} command={view.command || null} title={view.title || ""} onback={() => { if (view.fresh) connect(current); leftTerminal(current, view); go({ name: "detail", id: current.id }); }} />
  {:else if app.unlocked && current && view.name === "files"}
    <Files server={current} onback={() => go({ name: "detail", id: current.id })} at={view.at || ""} onedit={(path, at) => { app.view = { ...app.view, at }; openEditor(current.id, path); }} />
  {:else if app.unlocked && current && view.name === "more"}
    {#key view.kind}<More server={current} kind={view.kind} onback={() => go({ name: "detail", id: current.id })} onrun={(command, title) => go({ name: "term", id: current.id, command, title, fresh: true })} onplan={toPlan} />{/key}
  {:else if app.unlocked && current && view.name === "cfgedit" && view.path}
    {#key view.path}<CfgEdit server={current} path={view.path} onback={() => go(view.from && view.from.name !== "cfgedit" ? view.from : { name: "detail", id: current.id })} />{/key}
  {:else if app.unlocked && current && view.name === "agentchat" && view.agent}
    {#key view.agent.id}<AgentChat server={current} agent={view.agent} onback={() => go({ name: "detail", id: current.id })} onrun={(command, title) => go({ name: "term", id: current.id, command, title })} />{/key}
  {/if}
</div>

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="scrim" class:open={!!app.sheet} id="sheet" onclick={e => e.target === e.currentTarget && close()}>
  <div class="panel" id="panel">
    {#if last}
      {#key last}
        {#if last.kind === "server"}
          <ServerForm server={last.id ? serverById(last.id) : null} onclose={close} onremoved={() => { close(); go({ name: "list" }); }} />
        {:else if last.kind === "settings"}
          <Settings onclose={close} onplan={toPlan} />
        {:else if last.kind === "tools"}
          <ToolList server={serverById(last.id)} onopen={kind => { close(); go({ name: "more", id: last.id, kind }); }} onplan={toPlan} />
        {:else if last.kind === "monitor" && Monitor}
          <Monitor server={serverById(last.id)} onplan={toPlan} onrun={(command, title) => { close(); go({ name: "term", id: last.id, command, title, mon: true }); }} />
        {:else if last.kind === "termkit"}
          {#if kit.ctl}<TermKit ctl={kit.ctl} />{/if}
        {:else if last.kind === "agents"}
          <Agents server={serverById(last.id)} onrun={(command, title) => { close(); go({ name: "term", id: last.id, command, title }); }} />
        {/if}
      {/key}
    {/if}
  </div>
</div>

<datalist id="cities">{#each cities as n}<option value={n}></option>{/each}</datalist>
