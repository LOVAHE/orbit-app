<script>
  import { untrack } from "svelte";
  import DeskA from "./DeskA.svelte";
  import DeskB from "./DeskB.svelte";
  import Mobile from "./Mobile.svelte";
  import Icon from "./Icon.svelte";
  import Skel from "./Skel.svelte";
  import { shapeOf } from "../lib/skeleton.js";
  import { app } from "../lib/store.svelte.js";
  import { adapt, layout } from "../lib/adapt.js";
  import { statusOf } from "../lib/alerts.svelte.js";
  import { saveQuietly } from "../lib/crypto.js";
  import { cityLookup } from "../lib/place.js";
  import { errText, loc, t } from "../lib/i18n.svelte.js";
  import { isMobile } from "../lib/util.js";
  import { viewOf, watchView } from "../lib/view.svelte.js";
  import { loadAgents } from "../lib/agents.svelte.js";
  import { FAR_TICK, fillHistory } from "../lib/conn.js";

  let { server, onback, onedit, onshell, onagent, onfiles, onmore, ontools } = $props();
  const s = $derived(server);
  let mobile = $state(isMobile());
  let place = $state(untrack(() => (s.loc ? s.loc.city : "")));
  let typing = false;

  $effect(() => {
    const mq = matchMedia("(max-width: 700px)");
    const on = () => (mobile = mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  });
  $effect(() => {
    const city = s.loc ? s.loc.city : "";
    if (!typing) place = city;
  });

  const L = $derived(app.live[s.id]);
  const x = $derived(adapt(s));
  const shape = $derived(x ? null : shapeOf("x"));
  const ready = $derived(!!x);
  const lay = $derived(x && !mobile ? layout(x) : null);
  const hasKube = $derived(!!(x && x.h.kube));
  const kubeView = $derived(viewOf(s.id, "k8s"));
  const kube = $derived(kubeView && kubeView.data);

  $effect(() => {
    if (hasKube) return watchView(s.id, "k8s", 60000);
  });
  $effect(() => {
    if (L && L.state === "live") untrack(() => loadAgents(s.id));
  });
  $effect(() => {
    if (!app.view.range || !ready) return;
    const srv = s;
    untrack(() => fillHistory(srv));
    const t = setInterval(() => fillHistory(srv), FAR_TICK);
    return () => clearInterval(t);
  });
  const why = $derived.by(() => {
    if (!x) return { text: L && L.error ? errText(L.error, s) : "", color: "var(--down)" };
    if (x.alert) return { text: x.alert.text, color: `var(--${x.alert.level})` };
    const text = x.age>= 60 ? t("ago.h", { n: Math.floor(x.age / 60) }) : x.age>= 1 ? t("ago.min", { n: x.age }) : "";
    return { text, color: "var(--ink-3)" };
  });
  const facts = $derived.by(() => {
    if (!x) return [!L || L.state === "connecting" ? t("app.connecting") : ""];
    const ms = x.latency != null ? `${x.latency} ms` : null;
    if (mobile) return [x.osShort, x.upText, ms].filter(Boolean);
    const own = s.name && x.h.hostname && x.h.hostname !== s.name ? x.h.hostname : null;
    return [own, x.osShort, x.h.pve_version, [x.h.board_vendor, x.h.board_name].filter(Boolean).join(" "), x.cpuModel, x.upText, ms].filter(Boolean);
  });

  $effect(() => {
    document.body.classList.toggle("is-stale", !!x && x.stale);
    return () => document.body.classList.remove("is-stale");
  });

  function setPlace() {
    typing = false;
    const found = cityLookup(place);
    if (found) s.loc = found;
    else if (!place.trim()) delete s.loc;
    else {
      place = s.loc ? s.loc.city : "";
      return;
    }
    place = s.loc ? s.loc.city : "";
    saveQuietly();
  }

</script>

{#snippet actions()}
    <div class="act">
      <nav class="seg" id="range">
        {#each [[0, t("d.live")], [60, "1 h"], [1440, "24 h"]] as [r, label]}
          <button type="button" data-r={r} class:on={(app.view.range || 0) === r} onclick={() => (app.view.range = r)}>{label}</button>
        {/each}
      </nav>
      <label class="field locf"><input id="loc" list="cities" placeholder={t("app.location")} autocomplete="off" spellcheck="false" bind:value={place} oninput={() => (typing = true)} onchange={setPlace} /></label>
      <button type="button" class="btn btn-line btn-sm" id="shell" onclick={onshell}><Icon name="terminal" size={14} />{t("shell")}</button>
      <button type="button" class="btn btn-line btn-sm" id="agent" onclick={onagent}><Icon name="spark" size={14} />{t("agent")}</button>
      <button type="button" class="btn btn-line btn-sm" id="files" onclick={onfiles}><Icon name="folder" size={14} />{t("files")}</button>
      <button type="button" class="btn btn-line btn-sm" id="tools" onclick={ontools}><Icon name="grid" size={14} />{t("tl.title")}</button>
      <button type="button" class="btn btn-line btn-sm" id="edit" onclick={onedit}><Icon name="edit" size={14} />{t("m.edit")}</button>
    </div>
{/snippet}

<div class="wrap">
  <header class="top" style:min-height={shape && shape.top ? shape.top + "px" : null}>
    <button type="button" class="bkbtn" id="back" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb" class:hw={mobile && !!why.text}>
      <div class="l1"><i class="dot {statusOf(s)}" id="hdot"></i><h1 id="hname" class="vt-title">{s.name || (x && x.h.hostname) || s.host}</h1><span class="why" id="why" style="color:{why.color}">{why.text}</span></div>
      <div class="facts" id="hfacts">{#each facts as f, i}<span>{#if !mobile && f === (x && x.osShort)}<b>{f}</b>{:else}{f}{/if}{#if i < facts.length - 1}<i>·</i>{/if}</span>{/each}</div>
    </div>
    {#if !mobile}{@render actions()}{/if}
  </header>
  {#if mobile}{@render actions()}{/if}
  {#if !x}
    {#if shape && !(L && L.error)}<main class={mobile ? "mpage" : "dgrid"} id="dskel"><Skel {shape} /></main>{/if}
  {:else}
    {#if mobile}
      <main class="mpage" id="mgrid"><Mobile {x} {kube} {onmore} /></main>
    {:else}
      <main class="dgrid" id="grid"><DeskA {x} {lay} {onmore} /><DeskB {x} {lay} {kube} {onmore} /></main>
    {/if}
  {/if}
</div>
