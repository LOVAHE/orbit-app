<script>
  import Wheel from "./Wheel.svelte";
  import { app, keys, prefs } from "../lib/store.svelte.js";
  import { api } from "../lib/util.js";
  import { openBlob, saveQuietly, saveVault } from "../lib/crypto.js";
  import { connect } from "../lib/conn.js";
  import { applyTheme } from "../lib/session.js";
  import { saveFile } from "../lib/shell.js";
  import { SettingsAccountRows, SettingsAlertRows, serverChanged } from "#mode";
  import { errText, fmt, loc, setLang, t } from "../lib/i18n.svelte.js";
  import { clearActions } from "../lib/alerts.svelte.js";

  let { onclose, onplan } = $props();
  const acts = $derived(app.alertLog.filter(e => e.act).sort((a, b) => b.at - a.at).slice(0, 100));
  const actWhen = at => new Date(at).toLocaleString(loc.I.lang, { month: "2-digit", day: "2-digit", hour: "2-digit", minute: "2-digit" });
  const STEPS = [0, 1000, 2000, 3000, 5000, 10000, 15000, 30000, 60000];
  const LEVELS = [50, 60, 70, 75, 80, 85, 90, 95];
  const p = prefs();
  const I = $derived(fmt());
  let error = $state("");
  let accent = $state(window.OrbitAccent.getAccent());
  let file;
  const theme = $derived(p.theme || "auto");
  const alert = $derived(Object.assign({ cpu: 90, mem: 90, disk: 90 }, p.alert));
  const ix = n => String(n + (SettingsAccountRows ? 1 : 0)).padStart(2, "0");
  const stepItems = $derived(STEPS.map(ms => ({ ms, label: ms === 0 ? t("samp.fast") : t("secs", { n: ms / 1000 }) })));
  const levelItems = $derived(LEVELS.map(n => ({ n, label: I.pct(n) })));

  function pickTheme(v) {
    p.theme = v;
    applyTheme(v, true);
    saveQuietly();
  }

  function pickAccent(id) {
    p.accent = accent = id;
    window.OrbitAccent.apply(id);
    saveQuietly();
  }

  function toggleMotion() {
    p.motion = p.motion === "reduce" ? "full" : "reduce";
    window.OrbitMotion.setReducedMotion(p.motion === "reduce");
    saveQuietly();
  }

  function pickLang(l) {
    if (l === loc.I.lang) return;
    p.lang = l;
    setLang(l, true);
    saveQuietly();
  }

  async function exportBackup() {
    try {
      const v = await api("/vault");
      await saveFile(new Blob([JSON.stringify({ orbit: 1, user: keys.userId, vault: v.blob })], { type: "application/json" }), "orbit-backup.json");
    } catch (e) {
      error = errText(e.message);
    }
  }

  async function importBackup() {
    const f = file.files[0];
    if (!f) return;
    try {
      const j = JSON.parse(await f.text());
      if (j.orbit !== 1 || typeof j.vault !== "string") throw new Error("badfile");
      const old = await openBlob(j.vault);
      const have = new Set(app.vault.servers.map(s => s.id));
      const add = (old.servers || []).filter(s => s && s.id && s.host && s.user && s.key && !have.has(s.id));
      app.vault.servers.push(...add);
      try {
        await saveVault();
      } catch (e) {
        app.vault.servers = app.vault.servers.filter(s => !add.some(x => x.id === s.id));
        error = errText(e.message);
        file.value = "";
        return;
      }
      add.forEach(s => connect(app.vault.servers.find(x => x.id === s.id)));
      onclose();
    } catch (e) {
      error = errText("badfile");
    }
    file.value = "";
  }
</script>

{#snippet head(n, title, meta)}
  <div class="card-h pch"><span class="ix">{n}</span><h3>{title}</h3><span class="m">{meta}</span></div>
{/snippet}

{@render head("01", t("app.appearance"), "")}
<div class="prow"><span>{t("app.theme")}</span>
  <nav class="seg" id="p-theme">
    {#each [["light", "app.light"], ["dark", "app.dark"], ["auto", "app.auto"]] as [k, label]}
      <button type="button" data-t={k} class:on={k === theme} onclick={() => pickTheme(k)}>{t(label)}</button>
    {/each}
  </nav>
</div>
<div class="prow"><span>{t("app.accent")}</span></div>
<div class="swatches pacc" id="p-acc">
  {#each window.OrbitAccent.PRESETS as a}
    <button type="button" class="swatch" class:on={a.id === accent} data-a={a.id} aria-label={a.name} style="background:oklch({a.l || 0.56} {a.c} {a.h})" onclick={() => pickAccent(a.id)}></button>
  {/each}
</div>
<div class="prow"><span>{t("app.motion")}</span><button type="button" class="tg" class:on={p.motion === "reduce"} id="p-motion" aria-label={t("app.motion")} role="switch" aria-checked={p.motion === "reduce"} onclick={toggleMotion}><i></i></button></div>
<div class="prow"><span>{t("app.language")}</span></div>
<div class="langs" id="p-lang">
  {#each Object.entries(window.LOCALES) as [k, v]}<button type="button" data-l={k} class:on={k === loc.I.lang} onclick={() => pickLang(k)}>{v.name}</button>{/each}
</div>

{@render head("02", t("app.monitoring"), "")}
{#key loc.I.lang}
  <div class="prow"><span>{t("app.newint")}</span><div class="wheelbox pw"><Wheel id="p-int" items={stepItems} index={Math.max(0, STEPS.indexOf(p.interval != null ? p.interval : 2000))} onpick={it => { p.interval = it.ms; saveQuietly(); }} /></div></div>

  {@render head("03", t("t.alerts"), "")}
  {#each [["cpu", "v.cpu"], ["mem", "v.mem"], ["disk", "v.dsk"]] as [k, label]}
    <div class="prow"><span>{t(label)}</span><div class="wheelbox pw"><Wheel id={"p-al-" + k} items={levelItems} index={Math.max(0, LEVELS.indexOf(alert[k]))} onpick={it => { p.alert = { ...alert, [k]: it.n }; saveQuietly(); app.vault.servers.forEach(serverChanged); }} /></div></div>
  {/each}
{/key}
{#if SettingsAlertRows}<SettingsAlertRows />{/if}

{#if SettingsAccountRows}<SettingsAccountRows {head} {onplan} />{/if}

{@render head(ix(4), t("app.backup"), "")}
<div class="form"><div class="two">
  <button type="button" class="btn btn-secondary" id="p-exp" onclick={exportBackup}>{t("app.export")}</button>
  <button type="button" class="btn btn-secondary" id="p-imp" onclick={() => file.click()}>{t("app.import")}</button>
</div></div>
<input type="file" id="p-file" accept="application/json,.json" hidden bind:this={file} onchange={importBackup} />

{#if acts.length}
  {@render head(ix(5), t("plan.log"), acts.length)}
  <div class="acts" id="p-acts">
    {#each acts as e (e.k + e.id)}<div class="act1"><i class="dot {e.level}"></i><div class="tx"><b>{e.name}</b><code>{e.text}</code><time>{actWhen(e.at)}</time></div></div>{/each}
  </div>
  <div class="form"><button type="button" class="btn btn-secondary" id="p-actclear" onclick={clearActions}>{t("al.clear")}</button></div>
{/if}
<div class="err" id="err">{error}</div>

<style>
  .acts { max-height: 320px; overflow-y: auto; overscroll-behavior: contain; display: grid; gap: 10px; margin: 2px 0 12px; }
  .act1 { display: flex; gap: 10px; align-items: baseline; min-width: 0; }
  .act1 .dot { flex: none; }
  .act1 .tx { flex: 1; min-width: 0; }
  .act1 b { font-weight: 500; margin-right: 8px; }
  .act1 code { font: 400 12px/1.5 var(--font-mono); color: var(--ink-2); overflow-wrap: anywhere; }
  .act1 time { display: block; font-size: var(--text-label); color: var(--ink-3); }
</style>
