<script>
  import Icon from "./Icon.svelte";
  import Procs from "./more/Procs.svelte";
  import Ctn from "./more/Ctn.svelte";
  import Kube from "./more/Kube.svelte";
  import Snap from "./more/Snap.svelte";
  import Journal from "./more/Journal.svelte";
  import Tools from "./more/Tools.svelte";
  import Sites from "./more/Sites.svelte";
  import Firewall from "./more/Firewall.svelte";
  import Topology from "./more/Topology.svelte";
  import Configs from "./more/Configs.svelte";
  import AlertRule from "./AlertRule.svelte";
  import { ruleOf } from "../lib/alerts.svelte.js";
  import { adapt } from "../lib/adapt.js";
  import { t } from "../lib/i18n.svelte.js";
  import { rise } from "./motion.js";

  let { server, kind, onback, onrun = null, onplan = null } = $props();
  let query = $state("");
  const TITLE = { proc: "s.procs", ctn: "s.ctn", k8s: "s.k8s", ifs: "s.ifaces", fs: "s.fs", svc: "s.svc", sen: "s.temps", ds: "s.ds", cpu: "s.cpu", mem: "s.mem", logs: "s.logs", ports: "s.ports", sec: "s.sec", jobs: "s.jobs" };
  TITLE.sites = "s.sites";
  TITLE.fw = "s.fw";
  TITLE.configs = "cfs.title";
  const x = $derived(adapt(server));
  const RULE = { cpu: "cpu", mem: "mem" };
  let ruleOpen = $state(false);
  const ruleOn = $derived(RULE[kind] ? ruleOf(server, RULE[kind]).on : false);
  const bare = $derived(kind === "cpu" || kind === "mem" || kind === "configs" || kind === "fs" || kind === "logs");
</script>

<div class="wrap mwrap" in:rise>
  <header class="top">
    <button type="button" class="bkbtn" id="mback" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb">
      <div class="l1"><h1>{server.name || (x && x.h.hostname) || server.host}</h1></div>
      <div class="facts" id="mtitle">{t(TITLE[kind] || "s.procs")}</div>
    </div>
    <div class="act">
      {#if RULE[kind]}<button type="button" class="btn btn-secondary btn-sm pbell" class:on={ruleOn} class:open={ruleOpen} id="pbell" aria-label={t("t.alerts")} aria-pressed={ruleOn} onclick={() => (ruleOpen = !ruleOpen)}><Icon name="bell" size={15} /></button>{/if}
      <label class="field mfilter"><Icon name="search" size={14} /><input id="mq" placeholder={t("more.filter")} autocomplete="off" spellcheck="false" bind:value={query} /></label>
    </div>
  </header>
  {#if RULE[kind] && ruleOpen}<AlertRule {server} rule={RULE[kind]} />{/if}
  <section class="mbody" class:card={!bare} class:bare id="mbody">
    {#if kind === "proc"}
      <Procs {server} {x} {query} />
    {:else if kind === "ctn"}
      <Ctn {server} {x} {query} />
    {:else if kind === "k8s"}
      <Kube {server} {query} />
    {:else if kind === "logs"}
      <Journal {server} {x} {query} {onrun} />
    {:else if kind === "ports" || kind === "sec" || kind === "jobs"}
      <Tools {server} {x} {kind} {query} {onrun} />
    {:else if kind === "sites"}
      <Sites {server} {query} />
    {:else if kind === "fw"}
      <Firewall {server} {query} />
    {:else if kind === "configs"}
      <Configs {server} {query} {onplan} />
    {:else if x}
      {#if kind === "fs"}
        <section class="card mcard" id="fscard"><Snap {server} {x} {kind} {query} {onrun} /></section>
        <Topology {server} {query} />
      {:else}
        <Snap {server} {x} {kind} {query} {onrun} />
      {/if}
    {/if}
  </section>
</div>

<style>
  .mbody { padding: 12px 6px 14px; overflow-x: auto; }
  .mbody.bare { padding: 0; overflow: visible; display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; }
  .mwrap :global(.arule) { margin-bottom: 6px; }
  .mfilter { width: 260px; }
  .pbell { width: 34px; padding: 0; color: var(--ink-3); }
  .pbell.on { color: var(--accent); }
  .pbell.open { background: var(--fill-strong); }
  @media (max-width: 700px) {
    .mwrap { padding: 0 10px 20px; }
    .mwrap .top { padding: 40px 6px 10px; }
    .mwrap .act { display: flex; gap: 6px; }
    .mfilter { flex: 1; width: auto; }
    .pbell { width: 44px; height: 44px; order: 2; }
    .mbody { padding: 10px 2px 12px; }
    .mbody.bare { padding: 0; }
  }
</style>
