<script>
  import { flip } from "svelte/animate";
  import Icon from "./Icon.svelte";
  import { app, data } from "../lib/store.svelte.js";
  import { statusOf } from "../lib/alerts.svelte.js";
  import { errText, fmt, t } from "../lib/i18n.svelte.js";
  import { pctOf } from "../lib/util.js";
  import { rise } from "./motion.js";
  import { openCast } from "../lib/cast.svelte.js";
  import { openAgentCast } from "../lib/agentcast.svelte.js";
  import { wide } from "../lib/wide.svelte.js";

  let { onopen, onadd } = $props();
  const I = $derived(fmt());
  const q = $derived(app.query.trim().toLowerCase());
  const servers = $derived(app.vault.servers.filter(s => !q || [s.name, s.host, s.user, s.loc && s.loc.city].some(v => v && v.toLowerCase().includes(q))));

  const snapOf = s => {
    const L = app.live[s.id];
    if (L) L.tick;
    const D = data.get(s.id);
    return D ? D.snap : null;
  };

  function metaOf(s) {
    const L = app.live[s.id];
    const d = snapOf(s);
    const text = !L || L.state === "connecting" ? t("app.connecting") : L.error ? errText(L.error, s) : d ? d.host.os.name.replace(" GNU/Linux", "").replace(/ \(.*\)/, "") : "";
    return [s.loc ? s.loc.city : "", text].filter(Boolean).join(" · ");
  }

  function figs(s) {
    const d = snapOf(s);
    if (!d) return [["—", "CPU"], ["—", t("k.memory")], ["—", t("c.in")], ["—", t("k.disk")]];
    const sum = d.storage.summary;
    return [[I.pct(d.cpu.total.pct, 1), "CPU"], [I.pct(pctOf(d.mem.used, d.mem.total)), t("k.memory")], [I.size(d.net.rx_bps, true), t("c.in")], [sum.total ? I.pct(pctOf(sum.used, sum.total)) : "—", t("k.disk")]];
  }
</script>

<div class="sgrid" id="cards">
  {#each servers as s, i (s.id)}
    <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
    <section class="card srv m-press" data-id={s.id} onclick={e => onopen(s.id, e.currentTarget.querySelector("h3"))} in:rise={{ delay: 40 + i * 35 }} animate:flip={{ duration: 300 }}>
      <div class="card-h"><i class="dot {statusOf(s)}" style="align-self:center"></i><h3>{s.name || s.host}</h3><span class="m" class:down={app.live[s.id] && app.live[s.id].error}>{metaOf(s)}</span></div>
      <div class="figs4">{#each figs(s) as [v, k]}<div><b>{v}</b><i>{k}</i></div>{/each}</div>
    </section>
  {/each}
  {#if !q && !(wide.on && servers.length)}
    <section class="card addc" class:two={servers.length > 0} in:rise={{ delay: 60 }}>
      {#if servers.length}<button type="button" class="btn btn-line m-press" id="acastgo" onclick={openAgentCast}><Icon name="spark" size={14} />{t("acast.title")}</button>{:else}<button type="button" class="btn btn-line m-press" onclick={onadd}><Icon name="plus" size={14} sw={2.2} />{t("add")}</button>{/if}
      {#if servers.length}<button type="button" class="btn btn-secondary m-press" id="cast" onclick={() => openCast({ title: "", targets: [] })}><Icon name="send" size={14} />{t("cast.title")}</button>{/if}
    </section>
  {/if}
</div>

<style>
  .sgrid { display: grid; grid-template-columns: repeat(auto-fill, minmax(330px, 1fr)); gap: 6px; }
  .addc.two { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 6px; align-content: start; }
  .addc .btn { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
</style>
