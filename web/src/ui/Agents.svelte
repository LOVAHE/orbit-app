<script>
  import { untrack } from "svelte";
  import { app } from "../lib/store.svelte.js";
  import { agents, loadAgents } from "../lib/agents.svelte.js";
  import { installCommand, launchCommand } from "../lib/launch.js";
  import { errText, t } from "../lib/i18n.svelte.js";

  let { server, onrun } = $props();
  const cur = $derived(agents[server.id] || null);
  const report = $derived(cur && cur.report);
  const error = $derived(cur && cur.error ? errText(cur.error) : "");
  const ROWS = [34, 22, 40, 28];
  const all = $derived(!!report && report.agents.every(a => a.checked));

  $effect(() => {
    untrack(() => loadAgents(server.id, true));
  });

  function pick(a) {
    if (!a.installed) return;
    onrun(launchCommand(a.path, report.tmux ? "orbit-" + a.id : ""), a.name);
  }

  function chat(a, e) {
    e.stopPropagation();
    app.sheet = null;
    app.selected = null;
    app.view = { range: 0, id: server.id, name: "agentchat", agent: { id: a.id, name: a.name, path: a.path, version: a.version || "" } };
  }

  function term(a, e) {
    e.stopPropagation();
    pick(a);
  }
</script>

<div class="card-h"><h3>{t("ag.pick")}</h3><span class="m" class:m-busy={!!cur && cur.busy} id="agm">{all ? t("ag.found", { n: report.agents.filter(a => a.installed).length, m: report.agents.length }) : ""}</span></div>
<div id="agl">
  {#if report}
    {#each report.agents as a, i (a.id)}
      {#if a.checked}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <div class="lrow" class:pick={a.installed} class:off={!a.installed} data-id={a.id} onclick={() => pick(a)}>
          <span class="n"><i class="dot {a.installed ? 'ok' : 'idle'}" style="margin-right:9px"></i>{a.name}<i>{a.version || ""}</i></span>
          {#if a.installed}
            <span class="opts">
              {#if a.chat}<button type="button" class="btn btn-line btn-sm ochat" data-id={a.id} onclick={e => chat(a, e)}>{t("ag.chat")}</button>{/if}
              <button type="button" class="btn btn-line btn-sm oterm" data-id={a.id} onclick={e => term(a, e)}>{t("ag.term")}</button>
            </span>
          {:else if a.can_install}
            <button type="button" class="btn btn-line btn-sm inst" data-id={a.id} onclick={() => onrun(installCommand(a.install), `${t("ag.install")} · ${a.name}`)}>{t("ag.install")}</button>
          {:else}
            <span class="v2" style="width:auto">{t("ag.needs", { tool: a.needs })}</span>
          {/if}
        </div>
      {:else}
        <div class="lrow skl"><i style="width:{ROWS[i % ROWS.length]}%"></i><i style="width:14%"></i></div>
      {/if}
    {/each}
  {:else if !error}
    {#each ROWS as w}<div class="lrow skl"><i style="width:{w}%"></i><i style="width:14%"></i></div>{/each}
  {/if}
</div>
<div class="err" id="err">{error}</div>

<style>
  .lrow { min-height: 40px; }
  .off .n, .off .v2 { opacity: 0.45; }
  .inst { flex: none; }
  .opts { display: flex; gap: 6px; flex: none; }
  .skl { justify-content: space-between; }
  .skl i { display: block; height: 10px; background: var(--fill-strong); animation: sk-pulse 1500ms ease-in-out infinite; }
</style>
