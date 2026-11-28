<script>
  import Grid from "../Grid.svelte";
  import Facts from "../Facts.svelte";
  import Logs from "../Logs.svelte";
  import Act from "../Act.svelte";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { loadView, viewOf, viewText, watchView } from "../../lib/view.svelte.js";

  let { server, x, query } = $props();
  const I = $derived(fmt());
  const v = $derived(viewOf(server.id, "containers"));
  const d = $derived(v && v.data);
  const rows = $derived(d ? d.items : x ? x.ctn : []);
  const locked = $derived(x ? x.cap("containers.docker") : null);
  let sort = $state(null);
  const size = b => (b == null ? "—" : I.size(b));
  const ports = c => [...new Set((c.ports || "").split(", ").map(p => p.replace(/^(0\.0\.0\.0|\[::\]|::):/, "")).filter(Boolean))].join(", ");
  const dot = c => (c.state === "running" ? (c.health === "unhealthy" ? "warn" : "ok") : c.state === "restarting" || c.state === "paused" ? "warn" : "idle");
  const cols = $derived([
    { k: "name", label: t("c.name"), m: 1, dot, text: c => c.name },
    { k: "image", label: t("c.image"), w: 230, dim: true, text: c => c.image },
    { k: "project", label: t("c.project"), w: 120, dim: true, text: c => c.project || "" },
    { k: "state", label: t("c.state"), w: 190, mw: 92, m: 2, tagcol: true, text: c => (matchMedia("(max-width: 700px)").matches ? c.state : c.status || c.state), warn: c => c.state === "restarting" || c.health === "unhealthy" },
    { k: "ports", label: t("c.ports"), w: 210, dim: true, text: ports },
    { k: "cpu", label: t("c.cpu"), w: 70, mw: 58, m: 3, r: true, val: c => (c.cpu_pct == null ? -1 : c.cpu_pct), text: c => (c.cpu_pct == null ? "—" : I.num(c.cpu_pct, 1)) },
    { k: "mem", label: t("c.mem"), w: 92, mw: 76, m: 4, r: true, val: c => c.mem_used || 0, text: c => size(c.mem_used) },
    { k: "net", label: t("c.net"), w: 170, r: true, dim: true, val: c => (c.net_rx || 0) + (c.net_tx || 0), text: c => (c.net_rx == null ? "—" : `↓ ${I.size(c.net_rx)} ↑ ${I.size(c.net_tx || 0)}`) },
  ]);
  const engine = $derived(d && d.engine ? d.engine.split(" ")[0] : "docker");
  const acts = c => (c.state === "running" || c.state === "restarting" || c.state === "paused" ? [{ kind: "ctn.restart", label: t("act.restart") }, { kind: "ctn.stop", label: t("act.stop"), danger: true }] : [{ kind: "ctn.start", label: t("act.start") }]).map(a => ({ ...a, a: c.name || c.id, c: engine }));
  const up = $derived(rows.filter(c => c.state === "running").length);

  $effect(() => watchView(server.id, "containers"));
</script>

<div class="mhead"><span id="ccount">{rows.length ? `${up} / ${rows.length}` : ""}{d && d.engine ? ` · ${d.engine}` : ""}</span><span class="err">{v && v.error && !d ? errText(v.error, server) : ""}</span></div>
{#if d && d.error && !rows.length}
  <p class="none">{d.error === "absent" ? t("ctn.absent") : locked ? locked.text : d.error}</p>
  {#if locked && locked.cmd}<p class="note"><code>{locked.cmd}</code></p>{/if}
{:else if d && !rows.length}
  <p class="none">{t("ctn.none")}</p>
{:else}
  <Grid id="cgrid" {cols} {rows} loading={!d && !(v && v.error)} alert={{ server, kind: "ctn", item: c => c.name, usual: () => false }} rowKey={c => c.id} bind:sort {query} text={c => `${c.name} ${c.image} ${c.project || ""} ${c.state} ${c.ports || ""}`} tag={c => ({ k: c.state, label: c.state, cls: c.state === "restarting" ? "warn" : "", m: ["running", "restarting", "paused", "dead"].includes(c.state) ? c.state : "stopped" })}>
    {#snippet detail(c)}
      <Facts pairs={[[t("c.id"), c.id], [t("c.image"), c.image], [t("c.cmd"), c.command], [t("c.state"), c.status], [t("c.health"), c.health], [t("c.created"), (c.created || "").replace(/ [+-]\d{4}.*$/, "")], [t("c.ports"), ports(c)], [t("c.networks"), c.networks], [t("c.mounts"), c.mounts], [t("c.project"), [c.project, c.service].filter(Boolean).join(" / ")], [t("c.mem"), c.mem_used == null ? "" : `${I.size(c.mem_used)} / ${size(c.mem_limit)}`], [t("c.blk"), c.blk_read == null ? "" : `${I.size(c.blk_read)} / ${size(c.blk_write)}`], [t("c.pids"), c.pids]]} />
      <Act {server} actions={acts(c)} ondone={() => loadView(server.id, "containers", true)} />
      <Logs load={n => viewText(server.id, "container.logs", c.id, "", n)} />
    {/snippet}
  </Grid>
{/if}
