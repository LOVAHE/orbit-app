<script>
  import Grid from "../Grid.svelte";
  import Segm from "../Segm.svelte";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { loadView, viewOf, watchView } from "../../lib/view.svelte.js";
  import Act from "../Act.svelte";
  import { pctOf } from "../../lib/util.js";

  let { server, query = "" } = $props();
  const I = $derived(fmt());
  const v = $derived(viewOf(server.id, "topology"));
  const d = $derived(v && v.data);
  const mobile = matchMedia("(max-width: 700px)").matches;
  const KINDS = ["disk", "part", "raid", "vg", "lv", "crypt", "vdev", "pool", "dataset", "volume", "bcache", "mpath", "dm"];
  const q = $derived(query.trim().toLowerCase());
  const hay = n => `${n.name} ${n.id} ${n.mount || ""} ${n.fs || ""} ${n.model || ""} ${n.level || ""}`.toLowerCase();
  const rows = $derived.by(() => {
    const out = [];
    const walk = (list, depth, pk) => {
      let any = false;
      list.forEach((n, i) => {
        const at = out.length;
        const key = `${pk}/${i}:${n.id}`;
        out.push({ n, depth, key });
        const sub = walk(n.children || [], depth + 1, key);
        if (q && !sub && !hay(n).includes(q)) out.length = at;
        else any = true;
      });
      return any;
    };
    if (d && d.nodes) walk(d.nodes, 0, "");
    return out;
  });
  const hidden = $derived(!!d && d.error === "absent" && !(d.nodes || []).length);
  const level = n => (n.health === "failed" ? "down" : n.health === "degraded" ? "warn" : "");
  const bits = n => [n.media && t("tp.m." + n.media), n.level, n.fs, n.model, n.temp != null && I.num(n.temp, 0) + "°"].filter(Boolean).join(" · ");
  const cols = $derived([
    { k: "name", label: t("c.name"), m: 1, text: () => "" },
    { k: "mount", label: t("c.mount"), w: 240, text: () => "" },
    { k: "meter", label: t("c.used"), w: 110, mw: 64, m: 2, text: () => "" },
    { k: "used", label: "", w: 96, r: true, text: () => "" },
    { k: "size", label: t("c.size"), w: 96, mw: 76, m: 3, r: true, text: () => "" },
  ]);

  const host = $derived((viewOf(server.id, "acthost") || {}).data);
  const storeActs = $derived.by(() => {
    if (!d || !d.nodes || !host) return [];
    const all = [];
    const walk = list => list.forEach(n => (all.push(n), walk(n.children || [])));
    walk(d.nodes);
    const out = [];
    const seen = new Set();
    for (const n of all) {
      if (n.link || seen.has(n.kind + n.name)) continue;
      seen.add(n.kind + n.name);
      if (n.kind === "pool" && host.bins.includes("zpool")) out.push(n.task === "scrub" ? { kind: "pool.scrubstop", id: "s" + n.name, label: t("tp.scrubstop", { n: n.name }), danger: true, a: n.name } : { kind: "pool.scrub", id: "s" + n.name, label: t("tp.scrub", { n: n.name }), a: n.name });
      const md = n.kind === "raid" && host.md.find(m => m.name === n.name);
      if (md && md.action === "idle") out.push({ kind: "md.check", id: "m" + n.name, label: t("tp.check", { n: n.name }), a: n.name });
    }
    return out.sort((a, b) => !!a.danger - !!b.danger);
  });
  const reloadAll = () => Promise.all([loadView(server.id, "topology", true), loadView(server.id, "acthost", true)]);

  $effect(() => watchView(server.id, "topology"));
  $effect(() => {
    loadView(server.id, "acthost");
  });
</script>

{#if !hidden}
  <section class="card mcard" id="tpcard">
  <div class="mhead"><span>{t("tp.title")}</span><span>{#if v && v.error && !d}<span class="err">{errText(v.error, server)}</span>{:else if d && d.nodes.length}<span class="cnt">{t("ndisks", { n: d.disks })}</span>{#if d.problems}<span class="bad"> · {t("tp.bad", { n: d.problems })}</span>{/if}{/if}</span></div>
  {#if !d}
    {#if !(v && v.error)}<Grid {cols} rows={[]} rowKey={() => 0} loading />{/if}
  {:else}
    {#if storeActs.length}<div class="tpbar" id="tpbar"><Act {server} actions={storeActs} ondone={reloadAll} /></div>{/if}
    <table class="dt tp" id="tpgrid">
      <thead>
        <tr>
          <th>{t("c.name")}</th>
          {#if !mobile}<th style="width:240px">{t("c.mount")}</th>{/if}
          <th style:width={mobile ? "64px" : "110px"}>{t("c.used")}</th>
          {#if !mobile}<th class="r" style="width:96px"></th>{/if}
          <th class="r" style:width={mobile ? "76px" : "96px"}>{t("c.size")}</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as r (r.key)}
          {@const n = r.n}
          <tr class="tr" class:link={n.link} data-id={n.id} data-kind={n.kind} data-depth={r.depth}>
            <td class="nm" style:padding-left={8 + r.depth * (mobile ? 10 : 18) + "px"}>
              {#if level(n)}<i class="dot {level(n)}"></i>{/if}{n.link ? "→ " : ""}{n.name}
              <span class="l2">{#if KINDS.includes(n.kind)}<span class="tag xs">{t("tp.k." + n.kind)}</span>{/if}{#if level(n)}<span class="tag xs {level(n)}">{t(n.health === "failed" ? "tp.failed" : "tp.degraded")}</span>{/if}{#if n.task && n.progress != null}<span class="tag xs">{t("tp.t." + n.task, { n: I.pct(n.progress, 0) })}</span>{/if}{#if mobile && n.mount && !n.link}<span class="bits">{n.mount}</span>{/if}{#if !n.link && bits(n)}<span class="bits">{bits(n)}</span>{/if}</span>
            </td>
            {#if !mobile}<td class="dim">{n.link ? "" : n.mount || ""}</td>{/if}
            <td>{#if !n.link && n.cap}<Segm v={pctOf(n.used, n.cap)} cls={pctOf(n.used, n.cap) >= 90 ? "warn" : ""} />{/if}</td>
            {#if !mobile}<td class="r dim">{!n.link && n.used != null && n.cap ? I.size(n.used) : ""}</td>{/if}
            <td class="r">{n.size ? I.size(n.size) : ""}</td>
          </tr>
        {/each}
      </tbody>
    </table>
    {#if !rows.length}<p class="none">{t("more.none")}</p>{/if}
  {/if}
  </section>
{/if}

<style>
  .tpbar { margin: 0 8px 14px; max-width: 720px; }
  .tpbar :global(.acts) { margin-top: 0; }
  .bad { color: var(--warn); }
  .tp th { padding-bottom: 8px; }
  .tp th:first-child { padding-left: 8px; }
  .tp td:last-child, .tp th:last-child { padding-right: 8px; }
  .tp td { height: 52px; }
  .tp .dot { margin-right: 8px; }
  .tp .l2 { display: block; margin-top: 3px; line-height: 1; overflow: hidden; text-overflow: ellipsis; }
  .tp .l2 .tag + .tag { margin-left: 4px; }
  .tp .l2 .warn { color: var(--warn); }
  .tp .l2 .down { color: var(--down); }
  .tp .bits { margin-left: 8px; font-size: 11px; color: var(--ink-3); }
  .tp tr.link td { color: var(--ink-3); }
  @media (max-width: 700px) {
    .tp td { height: 56px; }
  }
</style>
