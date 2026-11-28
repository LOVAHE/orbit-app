<script module>
  const spaceOpen = {};
</script>

<script>
  import { tick, untrack } from "svelte";
  import Icon from "../Icon.svelte";
  import Pick from "../Pick.svelte";
  import JournalCard from "../JournalCard.svelte";
  import Act from "../Act.svelte";
  import { api } from "../../lib/util.js";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { groupOf, joinGroupCommand } from "../../lib/group.js";
  import { sudoOff } from "../../lib/sudo.js";
  import { loadView, viewOf } from "../../lib/view.svelte.js";

  let { server, x, query, onrun = null } = $props();
  const I = $derived(fmt());
  let limited = $state("");
  const group = $derived(groupOf(limited));
  const locked = $derived(x ? x.cap("system.journal") : null);
  const host = $derived((viewOf(server.id, "acthost") || {}).data);
  const has = b => !!host && host.bins.includes(b);
  const KEEP = [["time", "2d"], ["time", "7d"], ["time", "30d"], ["size", "100M"], ["size", "500M"], ["size", "1G"]];
  const keepText = ([k, v]) => (k === "time" ? t("lg.keepd", { n: parseInt(v) }) : t("lg.keeps", { v: v.replace("M", " MB").replace("G", " GB") }));
  let keep = $state(1);
  let space = $state(null);
  let open = $state(untrack(() => !!spaceOpen[server.id]));
  let spaceErr = $state("");
  const journalActs = $derived(has("journalctl") ? [{ kind: "log.vacuum", label: t("lg.clean"), danger: true, a: KEEP[keep][0], b: KEEP[keep][1], lead: keepPick }] : []);
  const fileActs = $derived(has("logrotate") && host.files.includes("/etc/logrotate.conf") ? [{ kind: "log.logrotate", label: t("lg.force"), danger: true }] : []);
  const sized = (v, part) => (v == null ? "—" : `${part ? "≥ " : ""}${I.size(v)}`);
  const day = ts => new Date(ts * 1000).toLocaleDateString(I.lang, { month: "short", day: "numeric" });
  const jfacts = $derived(space ? [sized(space.journal), space.oldest && !space.limited ? t("lg.since", { d: day(space.oldest) }) : ""].filter(Boolean).join(" · ") : "");
  const sum = $derived(space && (space.journal != null || space.files != null) ? sized((space.journal || 0) + (space.files || 0), space.partial || (space.journalctl && space.journal == null)) : "");

  async function loadSpace() {
    try {
      space = await api("/journal/space", { id: server.id });
      spaceErr = "";
    } catch (e) {
      spaceErr = errText(e.message, server);
    }
  }

  async function flip(el) {
    const top = el.getBoundingClientRect().top;
    open = spaceOpen[server.id] = !open;
    await tick();
    const d = el.getBoundingClientRect().top - top;
    if (Math.abs(d) >= 1) window.scrollBy({ top: d, behavior: "instant" });
  }

  $effect(() => {
    loadView(server.id, "acthost");
    loadSpace();
  });
</script>

{#if limited}
  <div class="mhead jhead"><span>{locked ? locked.text : group ? t("a.group", { g: group }) : t("lg.limited")}{#if group && onrun && !sudoOff(server)}<button type="button" class="btn btn-line btn-sm jfix" data-fix={group} onclick={() => onrun(joinGroupCommand(group), t("a.group", { g: group }))}>{t("lg.grant")}</button>{/if}</span></div>
{/if}
{#snippet keepPick()}<label class="field jkeep"><Pick id="jkeep" label={t("lg.keep")} bind:value={keep} options={KEEP.map((k, i) => ({ value: i, label: keepText(k) }))} /></label>{/snippet}
{#snippet jLead()}<span class="jsl"><b>{t("lg.sysj")}</b><span class="jsx">{jfacts}</span></span>{/snippet}
{#snippet fLead()}<span class="jsl"><b>{t("lg.files")}</b><span class="jsx">{space ? sized(space.files, space.partial) : ""}</span></span>{/snippet}
<section class="card mcard jspace" class:open id="jspace">
  <button type="button" class="card-h jsh" id="jspaceh" aria-expanded={open} onclick={e => flip(e.currentTarget)}><Icon name="chevron" size={12} /><h3>{t("lg.space")}</h3><span class="m" id="jspacesum">{#if space}{sum || "—"}{:else if spaceErr}—{:else}<i class="jsk"></i>{/if}</span></button>
  {#if open}
    <div class="jsbody">
      {#if spaceErr}<p class="none err">{spaceErr}</p>{/if}
      {#if !space || space.journalctl}
        <div class="jsrow" id="jsj">{#key keep}<Act {server} actions={journalActs} lead={jLead} ondone={loadSpace} />{/key}</div>
      {/if}
      <div class="jsrow" id="jsf"><Act {server} actions={fileActs} lead={fLead} ondone={loadSpace} /></div>
    </div>
  {/if}
</section>
<section class="card mcard">
  <JournalCard {server} {query} bind:limited />
</section>

<style>
  .jhead { margin: 0 8px; padding: 10px 0 4px; }
  .jhead > span { display: flex; flex-wrap: wrap; align-items: center; gap: 8px 12px; }
  .jspace.mcard { padding-top: 4px; padding-bottom: 4px; }
  .jspace.open.mcard { padding-bottom: 10px; }
  .jsh { width: 100%; align-items: center; gap: 8px; min-height: 36px; padding: 6px 8px; border: 0; border-radius: 0; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  @media (hover: hover) {
    .jsh:hover { background: var(--fill); }
  }
  .jsh :global(svg) { flex: none; color: var(--ink-3); transition: transform var(--dur) var(--ease); }
  .jspace.open .jsh :global(svg) { transform: rotate(90deg); }
  .jsk { display: inline-block; width: 52px; height: 10px; vertical-align: middle; background: var(--fill-strong); animation: sk-pulse 1500ms ease-in-out infinite; }
  .jsbody { animation: open-in var(--dur) var(--ease); }
  @keyframes open-in { from { opacity: 0; transform: translateY(-4px); } to { opacity: 1; transform: none; } }
  :global(html[data-motion="reduce"]) .jsbody, :global(html[data-motion="reduce"]) .jsk { animation: none; }
  :global(html[data-motion="reduce"]) .jsh :global(svg) { transition: none; }
  .jsrow { margin: 0 8px 6px; }
  .jsrow :global(.acts) { margin-top: 6px; min-height: 40px; }
  .jsl { display: grid; gap: 2px; min-width: 0; margin-right: 8px; }
  .jsl b { font-weight: 600; font-size: var(--text-data); }
  .jsx { font-size: var(--text-label); color: var(--ink-3); overflow-wrap: anywhere; }
  .jsrow :global(.btn-end), .jsrow :global(.alead) { max-width: 100%; }
  .jkeep { height: 32px; padding: 0 10px; background: var(--fill); min-width: 0; flex: 0 1 auto; }
  .jkeep :global(.pick) { max-width: 100%; min-width: 0; text-overflow: ellipsis; border: 0; background: transparent; font: inherit; font-size: 13.5px; color: var(--ink); outline: none; }
  .err { color: var(--down); }
  @media (max-width: 700px) {
    .jsh { min-height: 44px; }
    .jkeep { height: 38px; }
    .jkeep :global(.pick) { font-size: 16px; }
  }
</style>
