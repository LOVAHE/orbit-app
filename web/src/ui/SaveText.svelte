<script>
  import { untrack } from "svelte";
  import Facts from "./Facts.svelte";
  import { errText, t } from "../lib/i18n.svelte.js";
  import { planSave, saveText } from "../lib/cfgedit.svelte.js";
  import { downloadFile } from "../lib/configs.svelte.js";
  import { diffLines, hunks } from "../lib/diff.js";
  import { copyText } from "../lib/shell.js";
  import { sudoOff } from "../lib/sudo.js";

  let { server, target, before, after, onback, onsaved = null, onreload = null, onagainst = null } = $props();
  let command = $state("");
  let busy = $state(false);
  let res = $state(null);
  let error = $state("");
  const lines = $derived(hunks(diffLines(before, after)));
  const HOW = { rename: "ed.m.rename", copy: "ed.m.copy", sudo: "ed.m.sudo" };
  const off = $derived(target.how === "sudo" && sudoOff(server));

  $effect(() => {
    const x = target;
    untrack(() => {
      command = "";
      if (off) return;
      planSave(server, x).then(c => (command = c)).catch(e => (error = errText(e.message, server)));
    });
  });

  async function save() {
    if (busy) return;
    busy = true;
    error = "";
    try {
      res = await saveText(server, target, after);
      if (res.state === "saved" && onsaved) onsaved(res.now);
    } catch (e) {
      error = errText(e.message, server);
    }
    busy = false;
  }

  const copy = () => copyText(res.command || command);
</script>

<section class="card svcard" id="edsheet">
  <Facts pairs={[[t("cf.c.path"), target.path], [t("ed.how"), t(HOW[target.how])], [t("ed.owner"), `${target.owner || target.uid}:${target.group || target.gid} ${target.mode}`]]} />
  <div class="cfdiff" id="eddiff">
    {#each lines as l, i (i)}
      {#if l.k === "…"}
        <div class="cfl gap"><span class="ln"></span><span class="tx">{t("cf.lines", { n: l.n })}</span></div>
      {:else}
        <div class="cfl" class:add={l.k === "+"} class:del={l.k === "-"}><span class="ln">{l.k === "-" ? l.a : l.b}</span><span class="tx">{l.k === " " ? " " : l.k} {l.t}</span></div>
      {/if}
    {/each}
  </div>
  {#if command}<code class="acmd" id="edcmd">{command}</code>{/if}
  {#if res && res.state !== "saved"}
    <div class="ares bad" id="edres" data-state={res.state}>{res.state === "conflict" ? t("ed.conflict") : res.state === "mismatch" ? t("ed.mismatch") : res.state === "refused" ? `${t("ed.notsaved")} · ${t("cf.denied")}` : t("ed.notsaved")}</div>
    {#if res.output && res.output.trim()}<pre class="aout">{res.output.trim()}</pre>{/if}
    <div class="arow">
      {#if res.state === "conflict"}
        {#if onreload}<button type="button" class="btn btn-sm btn-secondary" id="edreload" onclick={() => onreload(res.now)}>{t("ed.reload")}</button>{/if}
        {#if onagainst && res.now && res.now.state === "ok"}<button type="button" class="btn btn-sm btn-secondary" id="edagainst" onclick={() => onagainst(res.now)}>{t("ed.against")}</button>{/if}
      {:else if res.state === "mismatch"}
        {#if onreload}<button type="button" class="btn btn-sm btn-secondary" id="edreload" onclick={() => onreload(res.now)}>{t("ed.reload")}</button>{/if}
      {:else}
        <button type="button" class="btn btn-sm btn-secondary" id="edcopy" onclick={copy}>{t("app.copy")}</button>
        <button type="button" class="btn btn-sm btn-secondary" id="eddl" onclick={() => downloadFile(target.path, after)}>{t("app.download")}</button>
      {/if}
    </div>
  {/if}
  {#if error}<div class="ares bad" id="ederr">{error}</div>{/if}
  {#if off}<div class="edoff" id="edoff">{t("sd.off")}</div>{/if}
</section>
<footer class="cbar">
  <button type="button" class="btn btn-primary" class:m-busy={busy} id="edsave" disabled={busy || !command || (res && res.state !== "failed" && res.state !== "refused")} onclick={save}>{t("ed.save")}</button>
  <button type="button" class="btn btn-secondary" id="edback" disabled={busy} onclick={onback}>{t("ed.keep")}</button>
</footer>

<style>
  .edoff { margin-top: 10px; color: var(--ink-2); font-size: var(--text-label); }
  .svcard { padding: 14px 14px 12px; margin-bottom: 6px; }
  .cfdiff { margin-top: 12px; padding: 8px 0; background: var(--surface); font: 400 12px/1.5 var(--font-mono); user-select: text; -webkit-user-select: text; }
  .cfl { display: grid; grid-template-columns: 44px minmax(0, 1fr); }
  .cfl .ln { padding-right: 10px; text-align: right; color: var(--ink-3); user-select: none; -webkit-user-select: none; }
  .cfl .tx { white-space: pre-wrap; overflow-wrap: anywhere; padding-right: 10px; }
  .cfl.add .tx { color: var(--ok); }
  .cfl.del .tx { color: var(--down); }
  .cfl.gap .tx { color: var(--ink-3); }
  .acmd { display: block; margin-top: 12px; padding: 10px 12px; background: var(--surface); font: 500 12.5px/1.5 var(--font-mono); overflow-wrap: anywhere; user-select: text; -webkit-user-select: text; }
  .arow { display: flex; flex-wrap: wrap; gap: 6px; margin-top: 10px; }
  .ares { margin-top: 10px; font-weight: 600; color: var(--ok); }
  .ares.bad { color: var(--down); }
  .aout { margin: 6px 0 0; max-height: 180px; overflow: auto; font: 400 12px/1.5 var(--font-mono); white-space: pre-wrap; overflow-wrap: anywhere; color: var(--ink-2); user-select: text; -webkit-user-select: text; }
  .cbar { position: fixed; left: 0; right: 0; bottom: 0; z-index: 20; padding: 10px 16px calc(10px + env(safe-area-inset-bottom, 0px)); background: var(--bg); display: flex; gap: 8px; justify-content: center; }
  .cbar .btn { height: 44px; flex: 1; max-width: 420px; font-size: 14px; }
  .cbar .btn-secondary { flex: 0 0 auto; padding: 0 18px; }
  @media (max-width: 700px) {
    .cfl { grid-template-columns: 34px minmax(0, 1fr); }
    .arow .btn { height: 38px; }
  }
</style>
