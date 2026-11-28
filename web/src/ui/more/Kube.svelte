<script>
  import Grid from "../Grid.svelte";
  import Tags from "../Tags.svelte";
  import Facts from "../Facts.svelte";
  import Logs from "../Logs.svelte";
  import Act from "../Act.svelte";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { age, kubeSummary, loadView, viewOf, viewText, watchView } from "../../lib/view.svelte.js";
  import { pctOf } from "../../lib/util.js";
  import { goneOf } from "../../lib/alerts.svelte.js";
  import { loadSteps, twoTaps } from "../../lib/acts.svelte.js";

  let { server, query } = $props();
  const I = $derived(fmt());
  const v = $derived(viewOf(server.id, "k8s"));
  const d = $derived(v && v.data);
  const sum = $derived(kubeSummary(d));
  let tab = $state("pods");
  let ns = $state("");
  let pane = $state("logs");
  let podSort = $state(null);
  let workSort = $state(null);
  let nodeSort = $state(null);
  const spaces = $derived(d ? [...new Set([...d.pods, ...d.workloads].map(o => o.ns))].sort() : []);
  const inNs = o => !ns || o.ns === ns;
  const old = o => (o.created ? I.dur(age(o.created)) : "—");
  const podKey = p => p.ns + "/" + p.name;
  const workKey = w => `${w.ns}/${w.kind}/${w.name}`;
  const pods = $derived.by(() => {
    if (!d) return [];
    const gone = goneOf(server, "pod", new Set(d.pods.map(podKey))).map(it => ({ ghost: true, ns: it.slice(0, it.indexOf("/")), name: it.slice(it.indexOf("/") + 1), status: t("gone.kube"), level: "warn", ready: 0, total: 0, restarts: 0, node: "", ip: "", created: "", owner: "", containers: [], cpu_m: null, mem: null }));
    return [...gone, ...d.pods];
  });
  const works = $derived.by(() => {
    if (!d) return [];
    const gone = goneOf(server, "work", new Set(d.workloads.map(workKey))).map(it => {
      const [ns, kind, ...name] = it.split("/");
      return { ghost: true, ns, kind, name: name.join("/"), ready: 0, desired: 1, updated: 0, available: 0, created: "" };
    });
    return [...gone, ...d.workloads];
  });
  const nodes = $derived.by(() => {
    if (!d) return [];
    const gone = goneOf(server, "node", new Set(d.nodes.map(n => n.name))).map(name => ({ ghost: true, name, ready: false, schedulable: true, roles: [], pressure: [], version: "", os: "", kernel: "", runtime: "", arch: "", ip: "", created: "", cpu_m: 0, mem: 0, cpu_used_m: null, mem_used: null, pods: 0, pod_capacity: 0 }));
    return [...gone, ...d.nodes];
  });
  const cores = m => I.num(m / 1000, m % 1000 ? 1 : 0);
  const podCols = $derived([
    { k: "name", label: t("c.name"), m: 1, dot: p => (p.level === "ok" ? "ok" : p.level), text: p => p.name },
    { k: "ns", label: t("c.ns"), w: 150, dim: true, text: p => p.ns },
    { k: "status", label: t("c.state"), w: 170, mw: 120, m: 2, tagcol: true, text: p => p.status, warn: p => (p.level === "down" ? "down" : p.level !== "ok") },
    { k: "ready", label: t("c.ready"), w: 70, r: true, val: p => p.ready - p.total, text: p => `${p.ready}/${p.total}` },
    { k: "restarts", label: t("c.restarts"), w: 86, mw: 52, m: 3, r: true, val: p => p.restarts, text: p => p.restarts },
    { k: "cpu", label: "CPU", w: 70, r: true, dim: true, val: p => (p.cpu_m == null ? -1 : p.cpu_m), text: p => (p.cpu_m == null ? "—" : p.cpu_m + "m") },
    { k: "mem", label: t("c.mem"), w: 90, r: true, dim: true, val: p => p.mem || 0, text: p => (p.mem == null ? "—" : I.size(p.mem)) },
    { k: "node", label: t("c.node"), w: 150, dim: true, text: p => p.node },
    { k: "age", label: t("c.age"), w: 96, r: true, dim: true, val: p => (p.created ? age(p.created) : 0), text: old },
  ]);
  const workCols = $derived([
    { k: "name", label: t("c.name"), m: 1, dot: w => (w.ready >= w.desired ? "ok" : "warn"), text: w => w.name },
    { k: "ns", label: t("c.ns"), w: 150, dim: true, text: w => w.ns },
    { k: "kind", label: t("c.type"), w: 130, dim: true, tagcol: true, text: w => w.kind },
    { k: "bar", label: "", w: 90, mw: 78, m: 1.5, bar: w => pctOf(w.ready, Math.max(1, w.desired)), val: w => pctOf(w.ready, Math.max(1, w.desired)), warn: w => w.ready < w.desired },
    { k: "ready", label: t("c.ready"), w: 80, mw: 70, m: 2, r: true, val: w => w.ready - w.desired, text: w => (w.ghost ? t("gone.kube") : `${w.ready}/${w.desired}`), warn: w => w.ready < w.desired },
    { k: "updated", label: t("c.updated"), w: 96, r: true, dim: true, val: w => w.updated, text: w => w.updated },
    { k: "avail", label: t("c.avail"), w: 96, r: true, dim: true, val: w => w.available, text: w => w.available },
    { k: "age", label: t("c.age"), w: 96, r: true, dim: true, val: w => (w.created ? age(w.created) : 0), text: old },
  ]);
  const nodeState = n => n.ghost ? t("gone.kube") : [n.ready ? t("c.ready") : "NotReady", n.schedulable ? "" : t("k8.cordoned"), ...n.pressure].filter(Boolean).join(" · ");
  const nodeCols = $derived([
    { k: "name", label: t("c.name"), m: 1, dot: n => (n.ready ? (n.pressure.length || !n.schedulable ? "warn" : "ok") : "down"), text: n => n.name },
    { k: "roles", label: t("c.roles"), w: 150, dim: true, text: n => n.roles.join(", ") },
    { k: "state", label: t("c.state"), w: 190, mw: 110, m: 2, text: nodeState, warn: n => !n.ready || n.pressure.length > 0 },
    { k: "version", label: t("c.version"), w: 110, dim: true, text: n => n.version },
    { k: "cpu", label: "CPU", w: 120, r: true, val: n => n.cpu_used_m || 0, text: n => (n.cpu_used_m == null ? cores(n.cpu_m) : `${cores(n.cpu_used_m)} / ${cores(n.cpu_m)}`) },
    { k: "mem", label: t("c.mem"), w: 170, r: true, val: n => n.mem_used || 0, text: n => (n.mem_used == null ? I.size(n.mem) : `${I.size(n.mem_used)} / ${I.size(n.mem)}`) },
    { k: "pods", label: t("c.pods"), w: 90, mw: 70, m: 3, r: true, val: n => n.pods, text: n => `${n.pods}/${n.pod_capacity}` },
    { k: "ip", label: t("c.ip"), w: 130, dim: true, text: n => n.ip },
    { k: "age", label: t("c.age"), w: 96, r: true, dim: true, val: n => (n.created ? age(n.created) : 0), text: old },
  ]);
  const figs = $derived(sum ? [[t("k8.nodes"), `${sum.nodesReady}/${sum.nodes}`, sum.nodesReady < sum.nodes], [t("k8.pods"), `${sum.running}/${sum.pods}`, false], [t("k8.problems"), sum.bad.length, sum.bad.length > 0], [t("c.restarts"), I.num(sum.restarts), false]] : []);
  const nsTags = $derived.by(() => {
    if (!d) return [];
    const list = tab === "work" ? works : pods;
    return spaces.map(s => ({ k: s, label: s, n: list.filter(o => o.ns === s).length })).filter(g => g.n > 0 || g.k === ns);
  });
  const tabs = $derived(d ? [["pods", t("k8.pods"), d.pods.filter(inNs).length], ["work", t("k8.work"), d.workloads.filter(inNs).length], ["nodes", t("k8.nodes"), d.nodes.length]] : []);

  const reloadK = () => loadView(server.id, "k8s", true);
  let scaleTo = $state({});
  const scaleOf = w => scaleTo[workKey(w)] ?? String(w.desired);
  loadSteps();
  const scalable = w => !w.ghost && (w.kind === "Deployment" || w.kind === "StatefulSet");
  const workActs = w => [
    ...(scalable(w) ? [{ kind: "work.scale", label: t("k8.scale"), danger: twoTaps(`work.scale:${scaleOf(w).trim()}`), a: w.ns, b: `${w.kind.toLowerCase()}/${w.name}:${scaleOf(w).trim()}`, c: d.tool }] : []),
    { kind: "work.restart", label: t("act.rollout"), a: w.ns, b: `${w.kind.toLowerCase()}/${w.name}`, c: d.tool },
  ];
  const nodeActs = n => [n.schedulable ? { kind: "node.cordon", label: t("k8.cordon"), a: n.name, c: d.tool } : { kind: "node.uncordon", label: t("k8.uncordon"), a: n.name, c: d.tool }, { kind: "node.drain", label: t("k8.drain"), danger: true, a: n.name, c: d.tool }];

  $effect(() => watchView(server.id, "k8s"));
</script>

<div class="mhead"><span id="ktool">{d && d.tool ? d.tool : ""}</span><span class="err">{v && v.error && !d ? errText(v.error, server) : ""}</span></div>
{#if d && d.error}
  <p class="none" id="kerr">{d.error === "absent" ? t("k8.absent") : d.error}</p>
{:else if !d}
  {#if !(v && v.error)}<Grid cols={podCols} rows={[]} rowKey={() => 0} loading />{/if}
{:else}
  <div class="dfigs kfigs" id="kfigs">{#each figs as [label, val, warn]}<div><small>{label}</small><b class:warn>{val}</b></div>{/each}</div>
  <nav class="utabs" id="ktabs">{#each tabs as [k, label, n]}<button type="button" data-k={k} class:on={tab === k} onclick={() => (tab = k)}>{label} <i>{n}</i></button>{/each}</nav>
  {#if tab !== "nodes" && spaces.length > 1}
    <Tags nid="kns" tags={nsTags} on={ns || null} onpick={k => (ns = ns === k ? "" : k)} />
  {/if}
  {#if tab === "pods"}
    <Grid id="kpods" cols={podCols} rows={pods.filter(inNs)} alert={{ server, kind: "pod", item: podKey, usual: () => false }} rowKey={podKey} bind:sort={podSort} {query} text={p => `${p.name} ${p.ns} ${p.status} ${p.node}`} tag={p => ({ k: p.level, label: p.level === "ok" ? t("healthy") : p.status, cls: p.level === "ok" ? "" : p.level, m: p.level === "ok" ? "healthy" : p.level === "down" ? "failed" : "warning" })}>
      {#snippet detail(p)}
        <Facts pairs={[[t("c.owner"), p.owner], [t("c.node"), p.node], [t("c.ip"), p.ip], [t("c.created"), p.created.replace("T", " ").replace("Z", " UTC")]]} />
        <table class="dt ktable">
          <tbody>{#each p.containers as c}<tr><td><i class="dot {c.ready ? 'ok' : c.state === 'terminated' && c.reason === 'Completed' ? 'idle' : 'warn'}"></i>{c.name}</td><td class="dim">{c.image}</td><td>{c.reason || c.state}</td><td class="r dim">{c.restarts}</td></tr>{/each}</tbody>
        </table>
        <Act {server} actions={[{ kind: "pod.delete", label: t("act.delpod"), danger: true, a: p.ns, b: p.name, c: d.tool }]} ondone={() => loadView(server.id, "k8s", true)} />
        <nav class="utabs panes">{#each [["logs", t("more.logs")], ["describe", t("more.describe")]] as [k, label]}<button type="button" data-k={k} class:on={pane === k} onclick={() => (pane = k)}>{label}</button>{/each}</nav>
        {#key pane}<Logs plain={pane !== "logs"} load={n => viewText(server.id, pane === "logs" ? "k8s.logs" : "k8s.describe", p.ns, p.name, n)} />{/key}
      {/snippet}
    </Grid>
  {:else if tab === "work"}
    <Grid id="kwork" cols={workCols} rows={works.filter(inNs)} alert={{ server, kind: "work", item: workKey, usual: () => false }} rowKey={w => w.kind + "/" + w.ns + "/" + w.name} bind:sort={workSort} {query} text={w => `${w.name} ${w.ns} ${w.kind}`} tag={w => ({ k: w.kind, label: w.kind })}>
      {#snippet detail(w)}
        <Facts pairs={[[t("c.ns"), w.ns], [t("c.type"), w.kind], [t("c.ready"), `${w.ready}/${w.desired}`], [t("c.created"), w.created.replace("T", " ").replace("Z", " UTC")]]} />
        {#snippet replicas()}{#if scalable(w)}<label class="field kscale"><input class="kreplicas" type="number" min="0" max="999" inputmode="numeric" aria-label={t("k8.replicas")} value={scaleOf(w)} oninput={e => (scaleTo = { ...scaleTo, [workKey(w)]: e.target.value })} /></label>{/if}{/snippet}
        {#if !w.ghost}<Act {server} lead={replicas} actions={workActs(w)} ondone={reloadK} />{/if}
      {/snippet}
    </Grid>
  {:else}
    <Grid id="knodes" cols={nodeCols} rows={nodes} alert={{ server, kind: "node", item: n => n.name, usual: () => false }} rowKey={n => n.name} bind:sort={nodeSort} {query} text={n => `${n.name} ${n.ip} ${n.roles.join(" ")}`}>
      {#snippet detail(n)}
        <Facts pairs={[[t("c.os"), n.os], [t("y.kernel"), `${n.kernel} ${n.arch}`], [t("c.runtime"), n.runtime], [t("c.version"), n.version], [t("c.ip"), n.ip], [t("c.created"), n.created.replace("T", " ").replace("Z", " UTC")]]} />
        {#if !n.ghost}<Act {server} actions={nodeActs(n)} ondone={reloadK} />{/if}
      {/snippet}
    </Grid>
  {/if}
{/if}

<style>
  .kfigs { margin: 2px 8px 14px; max-width: 720px; }
  .ktable { margin: 12px 0 0; }
  .ktable td { height: 26px; }
  .panes { margin: 14px 0 4px; }
  .kscale { width: 92px; height: 32px; padding: 0 10px; background: var(--fill); }
  .kscale input { width: 100%; text-align: right; }
  @media (max-width: 700px) {
    .kscale { height: 38px; }
    .kscale input { font-size: 16px; }
  }
  @media (max-width: 700px) {
    .ktable td:nth-child(2) { display: none; }
  }
</style>
