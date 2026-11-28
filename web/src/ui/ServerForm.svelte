<script>
  import { untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import Wheel from "./Wheel.svelte";
  import { app, prefs } from "../lib/store.svelte.js";
  import { api, randomId } from "../lib/util.js";
  import { cacheDel, saveVault } from "../lib/crypto.js";
  import { connect, forget } from "../lib/conn.js";
  import { cityLookup } from "../lib/place.js";
  import { serverChanged, serverRemoving } from "#mode";
  import { dropHistory } from "../lib/configs.svelte.js";
  import { errText, loc as locale, t } from "../lib/i18n.svelte.js";

  let { server = null, onclose, onremoved } = $props();
  const s = $derived(server);
  const first = untrack(() => ({ name: s ? s.name : "", host: s ? s.host : "", user: s ? s.user : "", port: s ? String(s.port) : "", place: s && s.loc ? s.loc.city : "" }));
  let name = $state(first.name);
  let host = $state(first.host);
  let user = $state(first.user);
  let port = $state(first.port);
  let place = $state(first.place);
  let key = $state("");
  let sudo = $state(untrack(() => !s || s.sudo !== false));
  const STEPS = [0, 1000, 2000, 3000, 5000, 10000, 15000, 30000, 60000];
  const usual = () => (prefs().interval != null ? prefs().interval : 2000);
  let every = $state(untrack(() => (s ? (s.interval == null ? 2000 : s.interval) : usual())));
  const steps = $derived(STEPS.map(ms => ({ ms, label: ms === 0 ? t("samp.fast") : t("secs", { n: ms / 1000 }) })));
  const isKey = v => v.includes("PRIVATE KEY-----") || v.trim().startsWith("-----BEGIN");
  let error = $state("");
  let busy = $state(false);
  let shake = $state(0);

  function fail(code) {
    error = errText(code);
    shake++;
  }

  async function remove() {
    if (busy) return;
    error = "";
    busy = true;
    try {
      await serverRemoving(s);
    } catch (err) {
      busy = false;
      return fail(err.message);
    }
    busy = false;
    busy = true;
    try {
      await dropHistory(s.id);
    } catch (err) {
      busy = false;
      return fail(err.message);
    }
    busy = false;
    await api("/disconnect", { id: s.id }).catch(() => {});
    forget(s.id);
    cacheDel(s.id);
    app.vault.servers = app.vault.servers.filter(x => x.id !== s.id);
    await saveVault();
    onremoved();
  }

  async function save() {
    const v = { name: name.trim(), host: host.trim(), port: port.trim() || "22", user: user.trim(), key: key.trim() };
    if (!v.host || !v.user || (!s && !v.key)) return fail("bad_key");
    const loc = cityLookup(place);
    if (place.trim() && !loc) return fail("bad_place");
    const before = s ? JSON.stringify(s) : null;
    const e = s || { id: randomId(), pin: null };
    e.interval = every;
    e.sudo = sudo;
    const moved = s && (s.host !== v.host || String(s.port) !== v.port);
    const retarget = s && (moved || s.user !== v.user);
    Object.assign(e, { name: v.name, host: v.host, port: v.port, user: v.user });
    if (v.key) e.key = isKey(v.key) ? v.key + "\n" : v.key;
    if (moved) {
      e.pin = null;
      if (e.loc && e.loc.src !== "user") delete e.loc;
    }
    if (loc && !(e.loc && e.loc.city === loc.city)) e.loc = loc;
    if (!place.trim() && e.loc && e.loc.src === "user") delete e.loc;
    if (!s) app.vault.servers.push(e);
    busy = true;
    const saved = saveVault();
    connect(app.vault.servers.find(x => x.id === e.id));
    try {
      await saved;
    } catch (err) {
      busy = false;
      if (s) Object.assign(s, JSON.parse(before));
      else {
        forget(e.id);
        app.vault.servers = app.vault.servers.filter(x => x.id !== e.id);
      }
      return fail(err.message);
    }
    busy = false;
    if (retarget) serverChanged(e);
    onclose();
  }
</script>

{#key shake}
  <div class:m-shake={shake> 0}>
    <div class="card-h"><h3>{s ? t("m.edit") : t("add")}</h3></div>
    <div class="form">
      <div class="two">
        <label class="field"><input id="f-name" placeholder={t("app.name")} bind:value={name} /></label>
        <label class="field"><input id="f-host" placeholder={t("app.host")} autocapitalize="off" autocorrect="off" autocomplete="off" spellcheck="false" bind:value={host} /></label>
      </div>
      <div class="two">
        <label class="field"><input id="f-user" placeholder={t("app.user")} autocapitalize="off" autocorrect="off" autocomplete="off" spellcheck="false" bind:value={user} /></label>
        <label class="field"><input id="f-port" placeholder={`${t("app.port")} 22`} inputmode="numeric" bind:value={port} /></label>
      </div>
      <label class="field"><input id="f-loc" list="cities" placeholder={t("app.location")} autocomplete="off" spellcheck="false" bind:value={place} /></label>
      {#key locale.I.lang}
        <div class="prow"><span>{t("samp")}</span><div class="wheelbox pw"><Wheel id="samp" items={steps} index={Math.max(0, STEPS.indexOf(every))} onpick={it => (every = it.ms)} /></div></div>
      {/key}
      <div class="prow"><span>{t("sd.allow")}</span><button type="button" class="tg" class:on={sudo} id="f-sudo" aria-label={t("sd.allow")} role="switch" aria-checked={sudo} onclick={() => (sudo = !sudo)}><i></i></button></div>
      <textarea id="f-key" class:pw={!!key.trim() && !isKey(key)} placeholder={s ? "••••••••••••" : t("app.key")} spellcheck="false" autocapitalize="off" autocorrect="off" autocomplete="off" bind:value={key}></textarea>
      <div class="err" id="err">{error}</div>
      <div class="two">
        {#if !s}<button type="button" class="btn btn-secondary" id="f-x" onclick={onclose}><Icon name="arrowLeft" size={14} /></button>{/if}
        <button type="button" class="btn btn-primary" class:m-busy={busy} id="f-add" onclick={save}>{s ? t("app.save") : t("add")}</button>
        {#if s}<button type="button" class="btn btn-danger" id="f-rm" onclick={remove}>{t("m.remove")}</button>{/if}
      </div>
    </div>
  </div>
{/key}
