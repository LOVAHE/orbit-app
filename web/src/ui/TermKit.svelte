<script>
  import Wheel from "./Wheel.svelte";
  import { t } from "../lib/i18n.svelte.js";
  import { kit, termPrefs, setTerm, snippetsFor, saveSnippet, dropSnippet } from "../lib/termkit.svelte.js";
  import { SCHEMES, SIZES, SPACINGS, HEIGHTS, CURSORS, XTERM } from "../lib/termthemes.js";

  let { ctl } = $props();
  const PAGES = [["keys", "tk.keys"], ["snips", "tk.snips"], ["themes", "tk.themes"], ["prefs", "app.settings"]];
  const FKEYS = ["F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12"];
  const NAV = ["Home", "End", "PgUp", "PgDn", "Ins", "Del"];
  const CHORDS = ["C", "D", "Z", "L", "R", "A", "E", "U", "W"];
  const SHOWN = ["red", "green", "yellow", "blue", "magenta", "cyan"];

  const s = $derived(termPrefs());
  const snips = $derived(ctl ? snippetsFor(ctl.server.id) : []);
  const themes = $derived(ctl ? [{ id: "orbit", name: t("tk.default"), theme: { ...XTERM, ...(ctl.orbit || SCHEMES[0].theme) } }, ...SCHEMES] : SCHEMES);
  let editing = $state(null);
  const blank = () => ({ id: "", name: "", text: "", here: true });

  const sizeItems = SIZES.map(n => ({ n, label: String(n) }));
  const spaceItems = SPACINGS.map(n => ({ n, label: String(n) }));
  const heightItems = HEIGHTS.map(n => ({ n, label: n.toFixed(2) }));
  const size = $derived(s.size || (ctl ? ctl.baseSize : 13));
  const hold = e => e.preventDefault();

  function edit(sn) {
    editing = sn ? { id: sn.id, name: sn.name || "", text: sn.text, here: !!sn.server } : blank();
  }

  function save() {
    if (!editing || !editing.text.trim()) return;
    const id = editing.id || "s" + Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
    saveSnippet({ id, name: editing.name.trim(), text: editing.text.replace(/\r\n?/g, "\n"), server: editing.here ? ctl.server.id : null });
    editing = null;
  }

  function remove() {
    if (editing && editing.id) dropSnippet(editing.id);
    editing = null;
  }
</script>

<div class="tkit" id="tkit-panel">
  <nav class="seg tkseg" id="tk-pages">
    {#each PAGES as [k, label]}<button type="button" data-p={k} class:on={kit.page === k} onpointerdown={hold} onclick={() => { kit.page = k; editing = null; }}>{t(label)}</button>{/each}
  </nav>
  {#if kit.page === "keys"}
    <div class="tkgrid" id="tk-keys">
      {#each FKEYS as k}<button type="button" tabindex="-1" data-k={k} onpointerdown={hold} onclick={() => ctl.key(k)}>{k}</button>{/each}
      {#each NAV as k}<button type="button" tabindex="-1" data-k={k} onpointerdown={hold} onclick={() => ctl.key(k)}>{k}</button>{/each}
      {#each CHORDS as c}<button type="button" tabindex="-1" data-k={"C-" + c} onpointerdown={hold} onclick={() => ctl.key("C-" + c)}>Ctrl-{c}</button>{/each}
    </div>
  {:else if kit.page === "snips"}
    <div class="tksn" id="tk-snips">
      {#each snips as sn (sn.id)}
        {#if editing && editing.id === sn.id}
          {@render form()}
        {:else}
          <div class="tksrow" data-id={sn.id}>
            <button type="button" class="tksgo" tabindex="-1" onpointerdown={hold} onclick={() => ctl.type(sn.text)}>
              <b>{sn.name || sn.text.split("\n")[0]}</b><code>{sn.text.replace(/\n/g, " ⏎ ")}</code>
            </button>
            <span class="tksm">{sn.server ? t("tk.here") : t("tk.global")}</span>
            <button type="button" class="btn btn-ghost btn-sm tksed" onclick={() => edit(sn)}>{t("tk.edit")}</button>
          </div>
        {/if}
      {:else}
        {#if !editing}<p class="none">{t("tk.none")}</p>{/if}
      {/each}
      {#if editing && !editing.id}{@render form()}{/if}
      {#if !editing}<div class="tkbar"><button type="button" class="btn btn-secondary btn-sm" id="tk-add" onclick={() => edit(null)}>{t("tk.add")}</button></div>{/if}
    </div>
  {:else if kit.page === "themes"}
    <div class="tkth" id="tk-themes">
      {#each themes as th (th.id)}
        <button type="button" class="tkcard" class:on={s.theme === th.id} data-t={th.id} aria-pressed={s.theme === th.id} onpointerdown={hold} onclick={() => setTerm({ theme: th.id })}>
          <span class="tkprev" style="background:{th.theme.background};color:{th.theme.foreground}">
            <span class="tkfg">~ $</span>
            <span class="tkans">{#each SHOWN as c}<i style="background:{th.theme[c]}"></i>{/each}</span>
            <span class="tkans">{#each SHOWN as c}<i style="background:{th.theme["bright" + c[0].toUpperCase() + c.slice(1)]}"></i>{/each}</span>
          </span>
          <span class="tkname">{th.name}</span>
        </button>
      {/each}
    </div>
    <p class="tkonly">{t("tk.only")}</p>
  {:else}
    <div class="tkprefs" id="tk-prefs">
      <div class="prow"><span>{t("tk.size")}</span><div class="wheelbox pw"><Wheel id="tk-size" items={sizeItems} index={Math.max(0, SIZES.indexOf(size))} onpick={it => setTerm({ size: it.n })} /></div></div>
      <div class="prow"><span>{t("tk.spacing")}</span><div class="wheelbox pw"><Wheel id="tk-spacing" items={spaceItems} index={Math.max(0, SPACINGS.indexOf(s.spacing))} onpick={it => setTerm({ spacing: it.n })} /></div></div>
      <div class="prow"><span>{t("tk.height")}</span><div class="wheelbox pw"><Wheel id="tk-height" items={heightItems} index={Math.max(0, HEIGHTS.indexOf(s.height))} onpick={it => setTerm({ height: it.n })} /></div></div>
      <div class="prow"><span>{t("tk.cursor")}</span>
        <nav class="seg" id="tk-cursor">{#each CURSORS as c}<button type="button" data-c={c} class:on={s.cursor === c} onclick={() => setTerm({ cursor: c })}>{t("tk.c." + c)}</button>{/each}</nav>
      </div>
      <div class="prow"><span>{t("tk.blink")}</span><button type="button" class="tg" class:on={s.blink} id="tk-blink" role="switch" aria-label={t("tk.blink")} aria-checked={s.blink} onclick={() => setTerm({ blink: !s.blink })}><i></i></button></div>
      <div class="prow"><span>{t("tk.wide")}</span><button type="button" class="tg" class:on={s.wide} id="tk-wide" role="switch" aria-label={t("tk.wide")} aria-checked={s.wide} onclick={() => setTerm({ wide: !s.wide })}><i></i></button></div>
      <p class="tkonly">{t("tk.wideh")}</p>
      <div class="prow"><span>{t("tk.suggest")}</span><button type="button" class="tg" class:on={s.suggest} id="tk-suggest" role="switch" aria-label={t("tk.suggest")} aria-checked={s.suggest} onclick={() => setTerm({ suggest: !s.suggest })}><i></i></button></div>
    </div>
  {/if}
</div>

{#snippet form()}
  <div class="form tkform" id="tk-form">
    <input id="tk-name" placeholder={t("tk.name")} bind:value={editing.name} autocomplete="off" autocapitalize="off" spellcheck="false" />
    <textarea id="tk-text" rows="3" placeholder={t("tk.text")} bind:value={editing.text} autocomplete="off" autocapitalize="off" spellcheck="false"></textarea>
    <div class="prow"><span>{t("tk.here")}</span><button type="button" class="tg" class:on={editing.here} id="tk-here" role="switch" aria-label={t("tk.here")} aria-checked={editing.here} onclick={() => (editing.here = !editing.here)}><i></i></button></div>
    <div class="tkbar">
      <button type="button" class="btn btn-primary btn-sm" id="tk-save" disabled={!editing.text.trim()} onclick={save}>{t("app.save")}</button>
      <span class="btn-end">
        <button type="button" class="btn btn-secondary btn-sm" id="tk-cancel" onclick={() => (editing = null)}>{t("app.cancel")}</button>
        {#if editing.id}<button type="button" class="btn btn-danger btn-sm" id="tk-del" onclick={remove}>{t("tk.delete")}</button>{/if}
      </span>
    </div>
  </div>
{/snippet}
