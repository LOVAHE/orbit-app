<script>
  import Grid from "../Grid.svelte";
  import Facts from "../Facts.svelte";
  import Act from "../Act.svelte";
  import FwRules from "./FwRules.svelte";
  import { api } from "../../lib/util.js";
  import ActTry, { holding } from "../ActTry.svelte";
  import { errText, t } from "../../lib/i18n.svelte.js";
  import { loadView, viewOf, watchView } from "../../lib/view.svelte.js";
  import { sealedAct } from "../../lib/crypto.js";
  import { copyText } from "../../lib/shell.js";
  import { sudoOff } from "../../lib/sudo.js";

  let { server, query } = $props();
  const v = $derived(viewOf(server.id, "firewall"));
  const d = $derived(v && v.data);
  let tab = $state("");
  let portSort = $state(null);
  const pane = $derived(d && !d.readable ? "ports" : tab || "rules");
  const fam = f => (f === "v6" ? "IPv6" : f === "v4" ? "IPv4" : "");
  const dirOf = r => (r.dir ? t("fw.d." + r.dir) : "—");
  const portOf = r => r.port || t("fw.allports");
  const srcOf = r => r.source || t("fw.any");
  const zoned = $derived(!!d && d.backend === "firewalld");
  const allRules = $derived(!d ? [] : d.extra && d.extra.length ? [...d.rules, ...d.extra].sort((a, b) => (a.n || 0) - (b.n || 0)) : d.rules);
  const ifOf = r => [r.iif || (!r.oif ? r.iface : ""), r.oif].filter(Boolean).join(" → ");
  const tblOf = r => (r.at ? r.at.split(" ").slice(0, -1).join(" ") : "");
  const action = r => ({ k: r.action, label: t("fw.a." + r.action) });
  const reach = p => (p.reach === "open" ? { k: "open", label: t("fw.r.open"), cls: "warn", m: "exposed" } : p.reach === "limited" ? { k: "limited", label: t("fw.r.limited"), m: "info" } : p.reach === "closed" ? { k: "closed", label: t("fw.r.closed"), m: "healthy" } : { k: "unknown", label: t("fw.st.unknown"), m: "stopped" });
  const ruleCols = $derived([
    { k: "port", label: t("c.port"), w: 200, m: 1, text: portOf, warn: r => r.public },
    { k: "proto", label: t("c.proto"), w: 100, dim: true, text: r => (r.proto || "—").toUpperCase() },
    { k: "dir", label: t("fw.c.dir"), w: 110, dim: true, text: dirOf },
    { k: "src", label: t("c.source"), w: 220, m: 2, mw: 130, text: srcOf },
    { k: "iface", label: t("fw.c.iface"), w: 120, dim: true, text: r => r.iface || "—" },
    { k: "note", label: t("fw.c.note"), dim: true, text: r => r.comment || r.chain || "" },
    { k: "fam", label: t("c.ip"), w: 70, dim: true, text: r => fam(r.family) },
  ]);
  const portCols = $derived([
    { k: "port", label: t("c.port"), w: 200, m: 1, val: p => p.port, text: p => p.port, warn: p => p.reach === "open" },
    { k: "proto", label: t("c.proto"), w: 100, dim: true, text: p => p.proto.toUpperCase() },
    { k: "addr", label: t("c.addr"), w: 220, dim: true, text: p => p.addr },
    { k: "proc", label: t("c.proc"), m: 2, mw: 120, text: p => p.process || "—", sub: p => (p.pid ? String(p.pid) : "") },
  ]);
  const facts = $derived.by(() => {
    if (!d) return [];
    const level = d.state === "active" ? "ok" : "idle";
    return [
      [t("s.fw"), d.backend || t("fw.none"), "idle"],
      [t("c.state"), t("fw.st." + d.state), level],
      d.default_in && [t("fw.in"), t("fw.a." + d.default_in), d.default_in === "allow" && d.state === "active" ? "warn" : "idle"],
      d.default_out && [t("fw.out"), t("fw.a." + d.default_out), "idle"],
    ].filter(Boolean);
  });

  const editable = $derived(!!d && (d.backend === "ufw" || d.backend === "firewalld"));
  const ssh = $derived(+server.port || 22);
  let adding = $state(null);
  const blank = () => ({ action: "allow", port: "", proto: "tcp", source: "", zone: "", mode: "port", service: "" });
  const reload = () => loadView(server.id, "firewall", true);
  const done = res => {
    if (res && res.ok) adding = null;
    return reload();
  };
  const stateActs = $derived(
    !editable ? [] : d.state === "inactive" ? [{ kind: "fw.enable", label: t("fw.enable") }] : [{ kind: "fw.reload", label: t("fw.reload") }, { kind: "fw.disable", label: t("fw.disable"), danger: true }],
  );
  const withFw = (x, fw) => ({ ...x, seen: true, tried: (x.kind === "fw.enable" && !!d.enable_try) || (x.kind === "fw.reload" && !!d.reload_try), send: (path, b) => sealedAct(server, path, b).then(r => (r.tid && !r.wait && r.signin !== false ? api("/act/try", { id: server.id }).catch(() => {}).then(() => r) : r)), fw: { ...fw, ssh } });
  const addAct = $derived.by(() => {
    if (!adding) return [];
    const zone = zoned ? adding.zone || d.zone || "" : "";
    if (zoned && adding.mode === "svc") return [withFw({ kind: "fw.svc", label: t("fw.addit") }, { service: adding.service.trim(), zone })];
    return [withFw({ kind: "fw.add", label: t("fw.addit"), danger: adding.action === "deny" }, { action: adding.action, port: adding.port.trim(), proto: adding.proto, source: adding.source.trim(), zone })];
  });
  const deletable = r => editable && r.dir !== "fwd" && (!zoned || !!r.rich || !!r.port);
  const delAct = r => [withFw({ kind: "fw.delete", label: t("fw.del"), danger: true }, { action: r.action, port: r.port, proto: r.proto, source: r.source, dest: r.dest, dir: r.dir, iface: r.iface, zone: r.chain, family: r.family, rich: r.rich || "" })];

  let tick = $state(Date.now());
  const heldAt = $derived(d && d.held_in > 0 ? Date.now() + d.held_in * 1000 : 0);
  const heldTill = $derived(Math.max(heldAt, holding[server.id] || 0));
  const hold = $derived(heldTill > tick ? t("fw.held") : "");
  $effect(() => {
    if (heldTill <= tick) return;
    const id = setTimeout(() => ((tick = Date.now()), reload()), heldTill - tick + 500);
    return () => clearTimeout(id);
  });
  const copy = () => copyText(d.command);

  $effect(() => watchView(server.id, "firewall"));
</script>

<div class="mhead"><span></span><span class="err">{v && v.error && !d ? errText(v.error, server) : ""}</span></div>
{#if !d}
  {#if !(v && v.error)}<Grid cols={ruleCols} rows={[]} rowKey={() => 0} tag={action} loading />{/if}
{:else}
  <div class="checks" id="fwsum">
    {#each facts as [label, value, level]}
      <div class="lrow {level}"><span class="n"><i class="dot {level}" style="margin-right:9px"></i>{label}</span><span class="v" style="width:auto">{value}</span></div>
    {/each}
  </div>
  {#if d.tried && d.tried.trial}{#key d.tried.at}<div class="fwtried" id="fwtried"><ActTry res={d.tried} {server} last /></div>{/key}{/if}
  {#if editable}
    {#snippet addBtn()}<button type="button" class="btn btn-secondary btn-sm" id="fwaddbtn" class:on={!!adding} onclick={() => (adding = adding ? null : blank())}>{t("fw.add")}</button>{/snippet}
    <div class="fwbar" id="fwbar"><Act {server} lead={addBtn} actions={stateActs.map(x => withFw(x, {}))} ondone={reload} {hold} /></div>
    {#if adding}
      <section class="fwnew" id="fwnew">
        <div class="fwform">
          {#if zoned}<nav class="seg" id="fwmode">{#each [["port", "fw.byport"], ["svc", "fw.svc"]] as [k, label]}<button type="button" data-k={k} class:on={adding.mode === k} onclick={() => (adding.mode = k)}>{t(label)}</button>{/each}</nav>{/if}
          {#if zoned && adding.mode === "svc"}
            <label class="field"><input id="fwsvc" placeholder={t("fw.svc")} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={adding.service} /></label>
          {:else}
            <nav class="seg" id="fwact">{#each ["allow", "deny"] as k}<button type="button" data-k={k} class:on={adding.action === k} onclick={() => (adding.action = k)}>{t("fw.a." + k)}</button>{/each}</nav>
            <label class="field"><input id="fwport" placeholder={t("fw.port")} inputmode="numeric" autocomplete="off" spellcheck="false" bind:value={adding.port} /></label>
            <nav class="seg" id="fwproto">{#each [["tcp", "TCP"], ["udp", "UDP"], ["", ""]] as [k, label]}<button type="button" data-k={k || "both"} class:on={adding.proto === k} onclick={() => (adding.proto = k)}>{label || t("fw.both")}</button>{/each}</nav>
            <label class="field"><input id="fwsrc" placeholder={`${t("c.source")} · ${t("fw.any")}`} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={adding.source} /></label>
          {/if}
          {#if zoned && d.zones && d.zones.length > 1}<nav class="seg fwzones" id="fwzone">{#each d.zones as z}<button type="button" data-k={z} class:on={(adding.zone || d.zone) === z} onclick={() => (adding.zone = z)}>{z}</button>{/each}</nav>{/if}
        </div>
        {#key adding.mode}<Act {server} actions={addAct} ondone={done} {hold} />{/key}
      </section>
    {/if}
  {/if}
  {#if !d.readable && sudoOff(server)}
    {#if !editable}<div class="fwroot fwoff" id="fwroot" data-off="1">{t("sd.off")}</div>{/if}
  {:else if !d.readable && d.command}
    <div class="fwroot" id="fwroot">
      <span class="fwt">{t("fw.root")}</span>
      <code class="fwcmd" id="fwcmd">{d.command}</code>
      <div><button type="button" class="btn btn-sm btn-secondary" id="fwcopy" onclick={copy}>{t("app.copy")}</button></div>
    </div>
  {/if}
  <nav class="utabs" id="fwtab">
    {#if d.readable}<button type="button" data-k="rules" class:on={pane === "rules"} onclick={() => (tab = "rules")}>{t("fw.rules")} <i>{allRules.length}</i></button>{/if}
    <button type="button" data-k="ports" class:on={pane === "ports"} onclick={() => (tab = "ports")}>{t("fw.public")} <i>{d.listen.length}</i></button>
  </nav>
  {#if pane === "rules"}
    <FwRules rules={allRules} chains={d.chains || []} {zoned} {query}>
      {#snippet detail(r)}
        <Facts pairs={[[t("c.port"), r.port], [t("c.proto"), (r.proto || "").toUpperCase()], [t("fw.c.dir"), r.dir ? dirOf(r) : ""], [t("c.source"), r.set ? "" : srcOf(r)], [t("fw.c.dest"), r.dest], [t("fw.c.iface"), ifOf(r)], [t("fw.c.state"), r.state], [t("fw.c.set"), r.set ? (r.setn != null ? `${r.set} · ${r.setn}` : r.set) : ""], [t("fw.c.target"), [r.target, r.to].filter(Boolean).join(" ")], [t("fw.a.limit"), r.limit], [t("fw.c.note"), r.comment], [zoned ? t("fw.c.zone") : t("fw.c.chain"), r.at ? r.at.split(" ").pop() : r.chain], [t("fw.c.table"), tblOf(r)], [t("c.ip"), fam(r.family)]]} />
        {#if r.raw}<code class="fwraw">{r.raw}</code>{/if}
        {#if deletable(r)}<div class="fwdel"><Act {server} actions={delAct(r)} ondone={done} {hold} /></div>{/if}
      {/snippet}
    </FwRules>
  {:else}
    <Grid id="fwports" cols={portCols} rows={d.listen} rowKey={p => `${p.proto}:${p.port}`} bind:sort={portSort} {query} text={p => `${p.port} ${p.proto} ${p.addr} ${p.process}`} tag={reach} />
  {/if}
{/if}

<style>
  .checks { margin: 0 8px; max-width: 720px; }
  .checks .lrow { min-height: 34px; }
  .fwoff { color: var(--ink-2); font-size: var(--text-label); }
  .fwroot { display: grid; gap: 8px; margin: 14px 8px 0; padding: 10px 12px; background: var(--surface); max-width: 720px; }
  .fwt { font-weight: 600; }
  .fwcmd { display: block; font: 500 12.5px/1.5 var(--font-mono); overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; }
  .fwbar, .fwtried { margin: 4px 8px 0; max-width: 720px; }
  #fwaddbtn.on { background: var(--accent-soft); color: var(--accent-ink); }
  .fwnew { margin: 8px 8px 0; padding: 12px; background: var(--surface); max-width: 720px; }
  .fwform { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; min-width: 0; }
  .fwform .field { flex: 1 1 150px; min-width: 0; background: var(--fill); }
  .fwform .seg { flex: none; }
  .fwnew :global(.acts) { margin-top: 10px; }
  .fwzones { flex-wrap: wrap; }
  .fwdel :global(.acts) { margin-top: 8px; }
  .fwraw { display: block; margin-top: 10px; font: 400 12px/1.5 var(--font-mono); color: var(--ink-2); white-space: pre-wrap; overflow-wrap: anywhere; }
  .mhead + :global(.gt) { max-width: 720px; }
  .mhead + :global(.gt thead) { display: none; }
  .mhead + :global(.gt .skr td) { height: 36px; }
  @media (max-width: 700px) {
    .fwroot :global(.btn) { height: 38px; }
    .mhead + :global(.gt .skr td) { height: 44px; }
    .fwform { display: grid; grid-template-columns: minmax(0, 1fr); }
    .fwform .seg { display: flex; }
    .fwform .seg button { flex: 1; }
    .fwform .field input { font-size: 16px; }
    .fwform .field { height: 40px; }
  }
</style>
