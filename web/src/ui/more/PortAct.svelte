<script>
  import Act from "../Act.svelte";
  import Facts from "../Facts.svelte";
  import { api } from "../../lib/util.js";
  import { t } from "../../lib/i18n.svelte.js";

  let { server, pid, ondone = null } = $props();
  let proc = $state(null);
  let uid = $state(null);

  $effect(() => {
    let live = true;
    api("/view", { id: server.id, kind: "acthost", a: String(pid) })
      .then(r => live && ((uid = r.uid ?? null), (proc = (r.procs || []).find(p => p.pid === pid) || { pid, unit: "", gone: true })))
      .catch(() => {});
    return () => (live = false);
  });

  const acts = $derived(!proc || proc.gone ? [] : proc.unit ? [{ kind: "port.restart", label: t("act.restart"), a: pid, b: String(proc.start ?? "") }, { kind: "port.stop", label: t("act.stop"), danger: true, a: pid, b: String(proc.start ?? "") }] : [{ kind: "port.stop", label: t("act.term"), danger: true, a: pid, b: String(proc.start ?? ""), root: uid == null || proc.owner !== uid }]);
</script>

{#if proc && !proc.gone}
  <div class="ptact" data-unit={proc.unit}>
    {#if proc.unit}<Facts pairs={[[t("c.unit"), proc.unit]]} />{/if}
    <Act {server} actions={acts} {ondone} />
  </div>
{/if}

<style>
  .ptact { margin-top: 4px; }
</style>
