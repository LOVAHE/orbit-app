<script>
  import { tick, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import SaveText from "./SaveText.svelte";
  import { errText, t } from "../lib/i18n.svelte.js";
  import { changedLines, openFile, takeSeed, textOf, visualFor } from "../lib/cfgedit.svelte.js";
  import { rise } from "./motion.js";
  import { sudoOff } from "../lib/sudo.js";

  let { server, path, onback } = $props();
  let target = $state(null);
  let before = $state("");
  let text = $state("");
  let mode = $state("text");
  let stage = $state("edit");
  let error = $state("");
  let area = $state(null);
  let saved = $state(false);
  let flush = null;
  let seeded = untrack(() => takeSeed(server.id, path));
  const STATES = $derived({ unreadable: "cf.unreadable", denied: sudoOff(server) ? "sd.off" : "cf.denied", too_big: "cf.too_big", binary: "cf.binary", absent: "cf.absent", failed: "cf.failed" });
  const visual = $derived(target && target.editable ? visualFor(target.path, before, target) : null);
  const n = $derived(changedLines(before, text));
  const name = $derived((target ? target.path : path).split("/").pop());
  const facts = $derived(target ? [target.path, `${target.owner || target.uid}:${target.group || target.gid} ${target.mode}`, target.root ? t("ed.root") : ""].filter(Boolean).join(" · ") : path);

  function take(x, keep) {
    target = { ...x, asked: path };
    before = x.editable ? textOf(x) : "";
    if (!keep) text = before;
    stage = "edit";
    fit();
  }

  async function load() {
    error = "";
    try {
      take(await openFile(server, path), false);
      if (seeded != null && target.editable) {
        text = target.eol === "crlf" ? seeded.replace(/\r\n/g, "\n") : seeded;
        fit();
      }
      seeded = null;
      if (visual) mode = "visual";
    } catch (e) {
      error = errText(e.message, server);
    }
  }

  $effect(() => {
    untrack(load);
  });

  async function fit() {
    await tick();
    if (!area) return;
    area.style.height = "auto";
    area.style.height = area.scrollHeight + 2 + "px";
  }

  function onkey(e) {
    if (e.key !== "Tab" || e.shiftKey || e.altKey || e.ctrlKey || e.metaKey) return;
    e.preventDefault();
    area.setRangeText("\t", area.selectionStart, area.selectionEnd, "end");
    text = area.value;
    fit();
  }

  const settle = async () => !flush || (await flush());
  const discard = () => ((text = before), fit());
  const toText = async () => (await settle()) && ((mode = "text"), fit());
  const review = async () => (await settle()) && n && ((stage = "review"), scrollTo(0, 0));
</script>

<div class="wrap ewrap" in:rise id="cfgedit">
  <header class="top">
    <button type="button" class="bkbtn" id="edexit" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb">
      <div class="l1"><h1>{name}</h1></div>
      <div class="facts" id="edfacts">{facts}</div>
    </div>
  </header>
  {#if error}
    <section class="card ecard"><div class="ares bad" id="ederr">{error}</div><div class="arow"><button type="button" class="btn btn-sm btn-secondary" onclick={load}>{t("ed.reload")}</button></div></section>
  {:else if !target}
    <section class="card ecard sk" id="edload"></section>
  {:else if !target.editable}
    <section class="card ecard" id="ednone"><div class="ares bad">{t("ed.noedit")}{STATES[target.state] ? ` · ${t(STATES[target.state])}` : ""}</div></section>
  {:else if stage === "review"}
    <SaveText {server} {target} {before} after={text} onback={() => ((stage = "edit"), fit())} onsaved={x => (take(x, false), (saved = true))} onreload={x => (x && x.state === "ok" ? take(x, false) : load())} onagainst={x => take(x, true)} />
  {:else}
    {#if saved && !n}<div class="saved" id="edsaved">{t("ed.saved")}</div>{/if}
    {#if visual}
      <div class="mode"><nav class="seg" id="edmode"><button type="button" data-k="visual" class:on={mode === "visual"} onclick={() => (mode = "visual")}>{t("ed.visual")}</button><button type="button" data-k="text" class:on={mode === "text"} onclick={toText}>{t("ed.text")}</button></nav></div>
    {/if}
    {#if visual && mode === "visual"}
      {@const V = visual.component}
      <V {server} path={target.path} form={target.form} {before} {text} onchange={x => (text = x)} hold={f => (flush = f)} />
    {:else}
      <section class="card doc">
        <textarea id="edtext" bind:this={area} bind:value={text} oninput={fit} onkeydown={onkey} rows="4" wrap="off" autocomplete="off" autocorrect="off" autocapitalize="off" spellcheck="false" aria-label={target.path}></textarea>
      </section>
    {/if}
    <footer class="cbar">
      <button type="button" class="btn btn-primary" id="edreview" disabled={!n} onclick={review}>{t("ed.review", { n })}</button>
      <button type="button" class="btn btn-secondary" id="eddiscard" disabled={!n} onclick={discard}>{t("ed.discard")}</button>
    </footer>
  {/if}
</div>

<style>
  .ewrap { max-width: 1100px; padding-bottom: 96px; }
  .ewrap .idb { min-width: 0; }
  .ewrap .facts { overflow-wrap: anywhere; }
  .ecard { padding: 14px; margin-bottom: 6px; }
  .sk { min-height: 240px; }
  .saved { margin: 0 0 6px; padding: 10px 14px; background: var(--surface); color: var(--ok); font-weight: 600; }
  .mode { display: flex; align-items: center; margin: 0 0 6px; }
  .doc { padding: 0; margin-bottom: 6px; }
  textarea { display: block; width: 100%; min-height: 240px; box-sizing: border-box; padding: 12px 14px; border: 0; outline: 0; resize: none; overflow: hidden; background: transparent; color: var(--ink); font: 400 12.5px/1.6 var(--font-mono); tab-size: 4; white-space: pre; overflow-x: auto; }
  .ares { font-weight: 600; color: var(--down); }
  .arow { display: flex; gap: 6px; margin-top: 10px; }
  .cbar { position: fixed; left: 0; right: 0; bottom: 0; z-index: 20; padding: 10px 16px calc(10px + env(safe-area-inset-bottom, 0px)); background: var(--bg); display: flex; gap: 8px; justify-content: center; }
  .cbar .btn { height: 44px; flex: 1; max-width: 420px; font-size: 14px; }
  .cbar .btn-secondary { flex: 0 0 auto; padding: 0 18px; }
  @media (max-width: 700px) {
    .ewrap { padding: 0 10px 96px; }
    .ewrap .top { padding: 40px 6px 10px; }
    textarea { font-size: 16px; padding: 10px 12px; }
  }
</style>
