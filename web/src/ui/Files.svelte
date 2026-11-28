<script>
  import Icon from "./Icon.svelte";
  import Segm from "./Segm.svelte";
  import Act from "./Act.svelte";
  import { tick } from "svelte";
  import { api, b64u, enc, pctOf } from "../lib/util.js";
  import { errText, fmt, t } from "../lib/i18n.svelte.js";
  import { rise } from "./motion.js";
  import { onBack, saveFile } from "../lib/shell.js";

  let { server, onback, onedit = null, at = "" } = $props();
  const PREVIEW = 262144;
  const MIB = 1048576;
  const CHUNK = 25;
  const DOWNLOAD = 4096 * MIB;
  const I = $derived(fmt());
  let path = $state("");
  let entries = $state([]);
  let error = $state("");
  let busy = $state(false);
  let view = $state(null);
  let job = $state(null);
  let root = $state(false);
  let openKey = $state(null);
  let mode = $state(null);
  let newName = $state("");
  let dest = $state("");
  let destRoot = $state(false);
  let creating = $state(null);
  let pick = $state(null);
  $effect(() => {
    if (pick) return onBack(() => (pick = null));
  });
  const narrowQ = matchMedia("(max-width: 700px)");
  let narrow = $state(narrowQ.matches);
  $effect(() => {
    const on = () => (narrow = narrowQ.matches);
    narrowQ.addEventListener("change", on);
    return () => narrowQ.removeEventListener("change", on);
  });
  let picker;

  const isDir = e => e.kind === "d" || (e.kind === "l" && e.target === "d");
  const join = (dir, name) => (dir.endsWith("/") ? dir : dir + "/") + name;
  const crumbsOf = p => {
    const parts = p.split("/").filter(Boolean);
    return [{ name: "/", to: "/" }, ...parts.map((name, i) => ({ name, to: "/" + parts.slice(0, i + 1).join("/") }))];
  };
  const crumbs = $derived(crumbsOf(path));
  const p2 = n => String(n).padStart(2, "0");
  const when = s => {
    const d = new Date(s * 1000);
    return `${d.getFullYear()}-${p2(d.getMonth() + 1)}-${p2(d.getDate())} ${p2(d.getHours())}:${p2(d.getMinutes())}`;
  };

  async function run(work) {
    busy = true;
    error = "";
    try {
      await work();
    } catch (e) {
      error = errText(e.message, server);
    }
    busy = false;
  }

  const sorted = list => list.sort((a, b) => isDir(b) - isDir(a) || a.name.localeCompare(b.name));

  const load = (to, keep) => run(async () => {
    const y = scrollY;
    const r = await api("/files/list", { id: server.id, path: to });
    const same = r.path === path;
    path = r.path;
    root = !!r.root;
    if (!keep || !same) {
      openKey = null;
      mode = null;
      creating = null;
    }
    view = keep && same && view && r.entries.some(e => e.name === view.name) ? view : null;
    entries = sorted(r.entries);
    if (keep) {
      await tick();
      scrollTo(0, y);
    }
  });

  const done = res => {
    if (res && res.ok) {
      openKey = null;
      mode = null;
      creating = null;
    }
    return load(path, true);
  };

  const toggle = e => {
    if (openKey === e.name) {
      openKey = null;
      return;
    }
    openKey = e.name;
    mode = null;
    newName = e.name;
    dest = path;
    destRoot = false;
  };

  const describeRm = e => info => {
    const kind = info ? info.type : e.kind;
    const tags = [];
    if (kind === "d") {
      tags.push(t("fo.folder"));
      if (info.count == null || (info.partial && !info.count)) tags.push(t("fo.unread"));
      else if (!info.count) tags.push(t("fo.empty"));
      else tags.push(t(info.partial ? "fo.itemsmore" : "fo.items", { n: I.num(info.count) }));
      if (info.b === "tree") tags.push(t("fo.tree"));
    } else tags.push(kind === "l" ? t("fo.link") : t("fo.file"));
    if (e.root) tags.push(t("fo.root"));
    return { name: e.name, tags };
  };

  const browseTo = to => {
    pick = { ...(pick || {}), path: pick ? pick.path : to, busy: true, err: "" };
    api("/files/list", { id: server.id, path: to })
      .then(r => (pick = pick && { path: r.path, root: !!r.root, dirs: sorted(r.entries.filter(isDir)).map(x => x.name), busy: false, err: "" }))
      .catch(x => (pick = pick && { ...pick, busy: false, err: errText(x.message, server) }));
  };

  const choose = () => {
    dest = pick.path;
    destRoot = pick.root;
    pick = null;
  };

  async function fetchFile(file, max) {
    const r = await fetch("/api/files/get", {
      method: "POST",
      headers: { "content-type": "application/json" },
      credentials: "same-origin",
      body: JSON.stringify({ id: server.id, path: file, max }),
    });
    if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || "error");
    return new Uint8Array(await r.arrayBuffer());
  }

  const open = e => {
    if (isDir(e)) return load(join(path, e.name));
    return run(async () => {
      const bytes = await fetchFile(join(path, e.name), Math.min(PREVIEW, Math.max(1, e.size)));
      let text = null;
      try {
        text = new TextDecoder("utf-8", { fatal: e.size <= PREVIEW }).decode(bytes);
        if (/\u0000/.test(text)) text = null;
      } catch (x) {}
      view = { ...e, text };
    });
  };

  const sleep = ms => new Promise(done => setTimeout(done, ms));
  const stopped = () => new Error("stopped");

  function start(name, total, up) {
    job = { name, total, up, done: 0, rate: 0, from: Date.now(), base: 0, stop: null, cancelled: false };
  }

  function moved(done) {
    if (!job) return;
    job.done = done;
    const secs = (Date.now() - job.from) / 1000;
    if (secs > 0.3) job.rate = (done - job.base) / secs;
  }

  function cancel() {
    if (!job) return;
    job.cancelled = true;
    if (job.stop) job.stop();
  }

  function sendChunk(meta, blob, base) {
    return new Promise((done, fail) => {
      const x = new XMLHttpRequest();
      x.open("POST", "/api/files/chunk");
      x.setRequestHeader("content-type", "application/octet-stream");
      x.setRequestHeader("x-orbit-meta", b64u(enc(JSON.stringify(meta))));
      x.upload.onprogress = e => moved(base + e.loaded);
      x.onload = () => {
        let r = {};
        try {
          r = JSON.parse(x.responseText);
        } catch (e) {}
        if (x.status === 200) done(r);
        else fail(new Error(r.error || "error"));
      };
      x.onerror = () => fail(new Error("error"));
      x.onabort = () => fail(stopped());
      job.stop = () => x.abort();
      x.send(blob);
    });
  }

  async function transfer(work) {
    busy = true;
    error = "";
    try {
      await work();
    } catch (e) {
      if (!job || !job.cancelled) error = errText(e.message, server);
    }
    job = null;
    busy = false;
  }

  const download = e => transfer(async () => {
    if (e.size > DOWNLOAD) throw new Error("too_big");
    const file = join(path, e.name);
    const parts = [];
    let got = 0;
    let step = CHUNK;
    let fails = 0;
    start(e.name, e.size, false);
    while (got < e.size) {
      const stop = new AbortController();
      job.stop = () => stop.abort();
      try {
        const r = await fetch("/api/files/get", {
          method: "POST",
          headers: { "content-type": "application/json" },
          credentials: "same-origin",
          signal: stop.signal,
          body: JSON.stringify({ id: server.id, path: file, skip: got / MIB, count: step }),
        });
        if (!r.ok) throw new Error((await r.json().catch(() => ({}))).error || "error");
        const reader = r.body.getReader();
        const bits = [];
        let size = 0;
        for (;;) {
          const { done, value } = await reader.read();
          if (done) break;
          bits.push(value);
          size += value.length;
          moved(got + size);
        }
        if (!size) break;
        parts.push(new Blob(bits));
        got += size;
        fails = 0;
        if (size < step * MIB) break;
      } catch (err) {
        if (job.cancelled) throw stopped();
        if (++fails >= 5 || err.message === "no_file") throw err;
        step = Math.max(1, step >> 1);
        moved(got);
        await sleep(600 * fails);
      }
    }
    await saveFile(new Blob(parts), e.name);
  });

  const upload = () => transfer(async () => {
    const f = picker.files[0];
    picker.value = "";
    if (!f) return;
    const dest = join(path, f.name);
    const part = join(path, `.${f.name}.${f.size}-${f.lastModified}.orbit-part`);
    const where = async () => Math.min(f.size, (await api("/files/size", { id: server.id, path: part })).size);
    start(f.name, f.size, true);
    let off = await where();
    let step = CHUNK;
    let fails = 0;
    job.base = off;
    moved(off);
    for (;;) {
      const end = Math.min(f.size, off + step * MIB);
      try {
        const r = await sendChunk({ id: server.id, part, path: end === f.size ? dest : "", offset: off, total: f.size }, f.slice(off, end), off);
        if (r.size === end) fails = 0;
        else if (++fails >= 5) throw new Error("not_saved");
        off = Math.min(r.size, f.size);
        if (r.size === f.size && end === f.size) break;
      } catch (err) {
        if (job.cancelled) throw stopped();
        if (++fails >= 5) throw err;
        step = Math.max(1, step >> 1);
        await sleep(600 * fails);
        off = await where().catch(() => off);
      }
      moved(off);
    }
    await load(path);
  });

  load(at);
</script>

<div class="wrap fwrap" in:rise>
  <header class="top">
    <button type="button" class="bkbtn" id="fback" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb">
      <div class="l1"><h1>{server.name || server.host}</h1><span class="why" style="color:var(--down)" id="ferr">{error}</span></div>
      <div class="facts">{t("files")} · {server.user}@{server.host}</div>
    </div>
    <div class="act">
      <button type="button" class="btn btn-line btn-sm" id="fnewbtn" class:on={!!creating} onclick={() => (creating = creating ? null : { kind: "d", name: "" })}>{t("fo.new")}</button>
      <button type="button" class="btn btn-line btn-sm" class:m-busy={busy} id="fup" onclick={() => picker.click()}>{t("app.upload")}</button>
      <input type="file" hidden bind:this={picker} onchange={upload} id="fpick" />
    </div>
  </header>

  {#if job}
    <div class="job" id="fjob">
      <span class="jn">{job.up ? t("app.upload") : t("app.download")} · {job.name}</span>
      <Segm v={pctOf(job.done, job.total || 1)} />
      <span class="jp" id="fpct">{I.pct(pctOf(job.done, job.total || 1))}</span>
      <span class="jr">{I.size(job.done)} / {I.size(job.total)}{job.rate > 0 ? ` · ${I.size(job.rate, true)}` : ""}</span>
      <button type="button" class="btn btn-secondary btn-sm" id="fstop" onclick={cancel}>{t("app.cancel")}</button>
    </div>
  {/if}

  {#if creating}
    <section class="card fnew" id="fnew" in:rise>
      <div class="fform">
        <nav class="seg" id="fkind">{#each [["d", "fo.folder"], ["f", "fo.file"]] as [k, label]}<button type="button" data-k={k} class:on={creating.kind === k} onclick={() => (creating.kind = k)}>{t(label)}</button>{/each}</nav>
        <label class="field"><input id="fnewname" placeholder={t("fo.name")} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={creating.name} /></label>
      </div>
      {#key creating.kind}<Act {server} actions={[{ kind: creating.kind === "d" ? "file.mkdir" : "file.touch", label: t("fo.create"), a: path, b: creating.name, sudo: root }]} ondone={done} />{/key}
    </section>
  {/if}

  <nav class="crumbs" id="crumbs">
    {#each crumbs as c}<button type="button" onclick={() => load(c.to)}>{c.name}</button>{/each}
  </nav>

  <div class="fgrid" class:split={view}>
    <section class="card" id="flist">
      <table class="dt">
        <thead><tr><th>{t("c.name")}</th><th class="w-dev r">{t("c.fsize")}</th><th class="w-mod r">{t("c.modified")}</th><th class="w-own r">{t("c.owner")}</th><th class="w-s r"></th><th class="w-op"></th></tr></thead>
        <tbody>
          {#if busy && !entries.length}
            {#each [46, 30, 58, 38, 52, 26, 44, 34] as w}<tr class="frow skr"><td><i style="width:{w}%"></i></td><td class="r"><i style="width:50%"></i></td><td class="r"><i style="width:70%"></i></td><td class="r"><i style="width:60%"></i></td><td class="r"><i style="width:60%"></i></td><td></td></tr>{/each}
          {/if}
          {#each entries as e (e.name)}
            <tr class="frow" class:sel={view && view.name === e.name} class:open={openKey === e.name} onclick={() => open(e)}>
              <td class:dir={isDir(e)}>{#if isDir(e)}<Icon name="folder" size={13} />{/if}{e.name}{e.kind === "l" ? " →" : ""}</td>
              <td class="r">{isDir(e) ? "" : I.size(e.size)}</td>
              <td class="r dim">{when(e.mtime)}</td>
              <td class="r dim fown">{e.owner || ""}</td>
              <td class="r dim">{e.mode}</td>
              <td class="fop"><button type="button" class="fopb" data-op="more" aria-label={t("mon.acts")} onclick={ev => { ev.stopPropagation(); toggle(e); }}><Icon name="more" size={15} /></button></td>
            </tr>
            {#if openKey === e.name}
              <tr class="fdetr"><td colspan={narrow ? 3 : 6}>{@render detail(e)}</td></tr>
            {/if}
          {/each}
        </tbody>
      </table>
    </section>
    {#if view}
      <section class="card" id="fview" in:rise>
        <div class="card-h"><h3>{view.name}</h3><span class="m">{I.size(view.size)}</span></div>
        {#if view.text != null}<pre class="fpre">{view.text}</pre>{/if}
        <div class="form">
          {#if onedit && view.text != null}<button type="button" class="btn btn-line" id="fedit" onclick={() => onedit(join(path, view.name), path)}>{t("fo.edit")}</button>{/if}
          <button type="button" class="btn btn-secondary" id="fdl" onclick={() => download(view)}>{t("app.download")}</button>
        </div>
      </section>
    {/if}
  </div>
</div>

{#snippet detail(e)}
  {@const full = join(path, e.name)}
  <div class="fdet" id="fdet">
    <div class="fmeta">
      <span>{t("c.owner")} <b>{e.owner || "—"}{e.group ? ":" + e.group : ""}</b></span>
      <span>{t("fo.mode")} <b>{e.mode}</b></span>
      <span>{t("c.modified")} <b>{when(e.mtime)}</b></span>
      {#if e.root}<span class="tag xs" id="froot">{t("fo.root")}</span>{/if}
    </div>
    {#snippet ops()}
      <button type="button" class="btn btn-sm btn-secondary" data-op="rename" class:on={mode === "rename"} onclick={() => (mode = mode === "rename" ? null : "rename")}>{t("fo.rename")}</button>
      <button type="button" class="btn btn-sm btn-secondary" data-op="move" class:on={mode === "move"} onclick={() => (mode = mode === "move" ? null : "move")}>{t("fo.move")}</button>
    {/snippet}
    <div id="fopdel"><Act {server} lead={ops} actions={[{ kind: "file.rm", label: t("fo.delete"), danger: true, a: full, b: "", sudo: !!e.root, describe: describeRm(e) }]} ondone={done} /></div>
    {#if mode === "rename"}
      <div class="fform" id="fopren">
        <label class="field"><input id="frename" aria-label={t("fo.name")} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={newName} /></label>
        <Act {server} actions={[{ kind: "file.rename", label: t("fo.rename"), a: full, b: newName, sudo: !!e.root }]} ondone={done} />
      </div>
    {:else if mode === "move"}
      <div class="fform" id="fopmv">
        <div class="frow2">
          <label class="field"><input id="fdest" aria-label={t("fo.to")} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={dest} oninput={() => (destRoot = false)} /></label>
          <button type="button" class="btn btn-sm btn-secondary" id="fbrowse" onclick={() => browseTo(dest || path)}>{t("fo.browse")}</button>
        </div>
        <Act {server} actions={[{ kind: "file.move", label: t("fo.move"), a: full, b: dest, sudo: !!e.root || destRoot }]} ondone={done} />
      </div>
    {/if}
  </div>
{/snippet}

{#if pick}
  <div class="scrim open fpick" id="fpicker">
    <div class="panel">
      <div class="card-h"><h3>{t("fo.to")}</h3><span class="m" style="color:var(--down)">{pick.err}</span></div>
      <nav class="crumbs" id="fpcrumbs">{#each crumbsOf(pick.path) as c}<button type="button" onclick={() => browseTo(c.to)}>{c.name}</button>{/each}</nav>
      <div class="pdirs" class:m-busy={pick.busy} id="fpdirs">
        {#each pick.dirs || [] as d (d)}<button type="button" class="pdir" data-name={d} onclick={() => browseTo(join(pick.path, d))}><Icon name="folder" size={13} /><span>{d}</span></button>{/each}
      </div>
      <div class="form prow2">
        <button type="button" class="btn btn-primary" id="fhere" disabled={pick.busy || !pick.dirs} onclick={choose}>{t("fo.here")}</button>
        <button type="button" class="btn btn-secondary" id="fpcancel" onclick={() => (pick = null)}>{t("app.cancel")}</button>
      </div>
    </div>
  </div>
{/if}

<style>
  .crumbs { display: flex; flex-wrap: wrap; gap: 2px; margin-bottom: 6px; }
  .crumbs button { padding: 6px 10px; background: var(--surface); font-size: 12px; color: var(--ink-2); }
  .crumbs button:last-child { color: var(--ink); font-weight: 600; }
  .job { display: flex; align-items: center; gap: 12px; margin-bottom: 6px; padding: 8px 12px; background: var(--surface); font-size: var(--text-data); }
  .jn { flex: 1; min-width: 0; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .jp { width: 44px; text-align: right; font-weight: 600; }
  .jr { color: var(--ink-3); white-space: nowrap; }
  .fgrid { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; align-items: start; }
  .fgrid.split { grid-template-columns: minmax(0, 7fr) minmax(0, 5fr); }
  .frow { cursor: pointer; }
  .frow.sel td { background: var(--accent-soft); }
  .frow td:first-child { white-space: nowrap; overflow: hidden; text-overflow: ellipsis; max-width: 0; width: 100%; }
  .dir { font-weight: 600; }
  .dir :global(svg) { margin-right: 7px; vertical-align: -2px; color: var(--ink-3); }
  .fpre { margin: 0 0 10px; padding: 10px 12px; max-height: 60vh; overflow: auto; background: var(--fill); font: 400 12px/1.5 var(--font-mono); white-space: pre; tab-size: 4; }
  #fview .card-h h3 { text-transform: none; letter-spacing: 0; overflow: hidden; text-overflow: ellipsis; }
  #fview .btn { width: 100%; height: 38px; }
  #fview { padding-bottom: 12px; position: sticky; top: 70px; }
  .w-own { width: 110px; }
  .w-op, .fop { width: 34px; padding: 0 !important; text-align: center; }
  .fopb { width: 30px; height: 26px; display: inline-grid; place-items: center; color: var(--ink-3); cursor: pointer; }
  .fopb:hover, .frow.open .fopb { color: var(--accent); }
  .frow.open td, .fdetr td { background: var(--fill); }
  .fdetr td { padding: 0 8px 12px; white-space: normal; }
  .fdet { min-width: 0; }
  .fmeta { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 16px; padding-top: 8px; color: var(--ink-3); font-size: var(--text-label); }
  .fmeta b { color: var(--ink); font-weight: 600; overflow-wrap: anywhere; }
  .fdet :global(.btn.on) { background: var(--accent-soft); color: var(--accent-ink); }
  .fform { display: grid; gap: 8px; margin-top: 10px; min-width: 0; }
  .fform .field, .fnew .field { min-width: 0; background: var(--surface); }
  .fnew .field { background: var(--fill); }
  .frow2 { display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: 6px; align-items: center; }
  .fnew { margin-bottom: 6px; padding: 12px; }
  .fnew .fform { margin-top: 0; grid-template-columns: auto minmax(0, 1fr); align-items: center; }
  #fnewbtn.on { background: var(--accent-soft); color: var(--accent-ink); }
  #fview .form { display: grid; gap: 6px; }
  .pdirs { display: grid; gap: 2px; max-height: 46vh; overflow-y: auto; margin: 6px 0 10px; }
  .pdir { display: flex; align-items: center; gap: 8px; min-width: 0; padding: 9px 10px; background: var(--fill); text-align: left; font-size: var(--text-data); cursor: pointer; }
  .pdir span { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .pdir :global(svg) { flex: none; color: var(--ink-3); }
  .prow2 { display: grid; grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); gap: 6px; }
  .fpick .crumbs button { background: var(--fill); }
  @media (max-width: 700px) {
    .fwrap .field input { font-size: 16px; }
    .fwrap .act { grid-template-columns: minmax(0, 1fr) minmax(0, 1fr); }
    .fwrap .field { height: 40px; }
    .fnew .fform { grid-template-columns: minmax(0, 1fr); }
    .w-own, .fown { display: none; }
    .fwrap { padding: 0 10px 20px; }
    .fwrap .top { padding: 40px 6px 10px; }
    .fgrid.split { grid-template-columns: minmax(0, 1fr); }
    .frow td { height: 40px; }
    .w-op, .fop { width: 40px; }
    .fopb { width: 40px; height: 40px; }
    .fgrid.split #flist { display: none; }
    .job { flex-wrap: wrap; gap: 6px 10px; }
    .jn { flex-basis: 100%; }
    .jr { flex: 1; }
    #fview { position: static; }
    .w-mod, .frow td:nth-child(3), .w-s, .frow td:nth-child(5) { display: none; }
  }
</style>
