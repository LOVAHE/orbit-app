<script>
  import { tick, untrack } from "svelte";
  import Facts from "../Facts.svelte";
  import Icon from "../Icon.svelte";
  import { errText, fmt, t } from "../../lib/i18n.svelte.js";
  import { cfgOf, downloadFile, dropOrphans, dropVersion, fullOf, groupsOpen, hist, listRoot, listTree, loadHistory, setPaths, texts, versionText, versionsOf } from "../../lib/configs.svelte.js";
  import { diffLines, hunks } from "../../lib/diff.js";
  import { openEditor, openFile } from "../../lib/cfgedit.svelte.js";
  import { unfold } from "../motion.js";
  import { LimitNote } from "#mode";
  import { sudoOff } from "../../lib/sudo.js";

  let { server, query, onplan = null } = $props();
  const I = $derived(fmt());
  const ROOTS = ["/usr/local/etc", "/etc"];
  const PAGE = 200;
  const PIN = 50;
  let error = $state("");
  let tree = $state(null);
  let cur = $state({});
  let path = $state("");
  let sel = $state(null);
  let opened = $state([]);
  let gopen = $state(untrack(() => groupsOpen[server.id] || []));
  let qshut = $state([]);
  let whole = $state([]);
  let vopen = $state([]);
  let against = $state("prev");
  let sure = $state(null);
  let lost = $state({});
  let deep = $state({});
  let dopen = $state([]);
  const mq = matchMedia("(min-width: 1100px)");
  let wide = $state(mq.matches);
  const lifted = $derived.by(() => {
    const seen = new Set(tree ? tree.files.map(f => f.path) : []);
    return Object.values(deep).flatMap(d => (d.state === "ok" ? d.files : [])).filter(f => !seen.has(f.path) && seen.add(f.path));
  });
  const files = $derived(tree ? [...tree.files, ...lifted] : []);
  const split = $derived(wide && files.length > 0);
  const paths = $derived(cfgOf(server).paths);
  const h = $derived(hist[server.id] || null);
  const lim = $derived(h && h.lim);
  const full = $derived(fullOf(h));
  const when = at => new Intl.DateTimeFormat(window.LOCALES[I.lang].intl, { dateStyle: "medium", timeStyle: "medium" }).format(at);
  const brief = at => new Intl.DateTimeFormat(window.LOCALES[I.lang].intl, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" }).format(at);
  const STATES = $derived({ unreadable: "cf.root", denied: sudoOff(server) ? "sd.tag" : "cf.denied", too_big: "cf.too_big", binary: "cf.binary", absent: "cf.absent", failed: "cf.failed" });
  const SRC = { save: "cv.src.save", hand: "cfs.hand", first: "cv.src.first" };
  const dirOf = p => p.slice(0, p.lastIndexOf("/") + 1);
  const baseOf = p => p.slice(p.lastIndexOf("/") + 1) || p;
  const ownerOf = p => paths.find(x => p === x || p.startsWith(x + "/")) || null;
  const nSnaps = n => (n === 1 ? t("cfs.n1") : t("cfs.n", { n: I.num(n) }));
  const q = $derived((query || "").trim().toLowerCase());
  const hit = p => !q || p.toLowerCase().includes(q);

  const groupOf = p => {
    for (const r of ROOTS) {
      if (!p.startsWith(r + "/")) continue;
      const rest = p.slice(r.length + 1);
      const i = rest.indexOf("/");
      return i < 0 ? r : r + "/" + rest.slice(0, i);
    }
    return p.slice(0, p.lastIndexOf("/")) || "/";
  };

  const rows = $derived.by(() =>
    files.map(f => {
      const c = cur[f.path];
      const { list } = versionsOf(server, f.path);
      const st = c && c.state !== "ok" ? c.state : f.state !== "ok" ? f.state : "";
      return { ...f, user: !!ownerOf(f.path), state: STATES[st] ? st : "", ok: f.path.startsWith("/") && (c ? c.state === "ok" : f.state === "ok"), n: list.length, last: list[0] ? list[0].at : 0 };
    }),
  );
  const crowd = $derived.by(() => {
    const n = {};
    for (const r of rows) if (r.user) n[ownerOf(r.path)] = (n[ownerOf(r.path)] || 0) + 1;
    return n;
  });
  const pinned = $derived(rows.filter(r => (r.n || r.known || (r.user && crowd[ownerOf(r.path)] <= PIN)) && hit(r.path)).sort((a, b) => b.last - a.last || b.user - a.user || (a.path < b.path ? -1 : 1)));
  const groups = $derived.by(() => {
    const m = new Map();
    const at = k => {
      if (!m.has(k)) m.set(k, { key: k, files: [], all: 0, locked: [] });
      return m.get(k);
    };
    for (const r of rows) {
      if (!r.path.startsWith("/") || r.state === "absent" || inLock(r.path)) continue;
      const g = at(groupOf(r.path));
      g.all++;
      if (hit(r.path)) g.files.push(r);
    }
    for (const d of tree ? tree.locked : []) at(groupOf(d + "/-")).locked.push(d);
    return [...m.values()].filter(g => !q || g.files.length || g.locked.some(hit)).sort((a, b) => (a.key < b.key ? -1 : 1));
  });
  const matches = $derived(q ? rows.filter(r => hit(r.path)).length : 0);
  const pick = $derived(sel && rows.some(r => r.path === sel) ? sel : null);
  const picked = $derived(split && pick ? rows.find(r => r.path === pick) : null);
  const curOk = p => !!cur[p] && cur[p].state === "ok";
  const summary = $derived.by(() => {
    const parts = [];
    if (lim && !lim.files) parts.push(t("cv.devonly"));
    else if (lim && h.used) parts.push(t("cfs.feat"), t("cv.nfiles", { n: I.num(h.used.files), max: I.num(lim.files) }), t("cv.of", { n: I.size(h.used.bytes), max: I.size(lim.bytes) }));
    return parts.join(" · ");
  });
  const gOn = k => (q ? !qshut.includes(k) : gopen.includes(k));
  const inLock = p => !!tree && tree.locked.some(d => p.startsWith(d + "/") && groupOf(d + "/-") !== d);
  const subOf = d => rows.filter(r => r.path.startsWith(d + "/") && hit(r.path));
  const needsRoot = p => files.some(f => f.path === p && f.state === "unreadable");

  async function refresh() {
    try {
      tree = await listTree(server);
      error = "";
      await loadHistory(server);
    } catch (e) {
      error = errText(e.message, server);
    }
  }

  const loading = new Set();
  async function load(p) {
    if (!p.startsWith("/") || loading.has(p)) return;
    loading.add(p);
    try {
      const r = await openFile(server, p, needsRoot(p));
      const own = r.uid !== undefined && r.uid < 4294967295;
      cur = { ...cur, [p]: { state: r.state, size: r.size, mode: r.mode, owner: own ? r.owner || r.uid : undefined, group: own ? r.group || r.gid : undefined, text: r.state === "ok" ? r.text : "", via: r.via || "" } };
    } catch (e) {
    } finally {
      loading.delete(p);
    }
  }

  $effect(() => {
    untrack(() => {
      dropOrphans();
      refresh();
    });
    const on = () => (wide = mq.matches);
    mq.addEventListener("change", on);
    return () => mq.removeEventListener("change", on);
  });

  $effect(() => {
    q;
    untrack(() => (qshut = []));
  });

  $effect(() => {
    if (picked) untrack(() => !cur[picked.path] && load(picked.path));
  });

  async function add(e) {
    e.preventDefault();
    const p = path.trim().replace(/\/+/g, "/").replace(/(.)\/$/, "$1");
    if (!p.startsWith("/") || paths.includes(p)) return;
    try {
      await setPaths(server, [...paths, p]);
      path = "";
      await refresh();
    } catch (err) {
      error = errText(err.message, server);
    }
  }

  async function drop(p) {
    try {
      await setPaths(server, paths.filter(x => x !== p));
      const gone = x => x === p || x.startsWith(p + "/");
      if (sel && gone(sel)) sel = null;
      opened = opened.filter(x => !gone(x.slice(2)));
      await refresh();
    } catch (err) {
      error = errText(err.message, server);
    }
  }

  async function steady(el, change) {
    const top = el.getBoundingClientRect().top;
    change();
    await tick();
    const d = el.getBoundingClientRect().top - top;
    if (Math.abs(d) < 1) return;
    const box = el.closest(".cfside");
    if (box) box.scrollTop += d;
    else window.scrollBy({ top: d, behavior: "instant" });
  }

  const toggle = (list, k) => (list.includes(k) ? list.filter(x => x !== k) : [...list, k]);

  function choose(f, el, sec) {
    sure = null;
    if (split) {
      sel = f.path;
      return;
    }
    const k = sec + f.path;
    if (!opened.includes(k)) load(f.path);
    steady(el, () => (opened = toggle(opened, k)));
  }

  async function loadDir(d) {
    if (deep[d] && deep[d].state !== "failed") return;
    deep = { ...deep, [d]: { state: "loading" } };
    try {
      deep = { ...deep, [d]: await listRoot(server, d) };
    } catch (e) {
      deep = { ...deep, [d]: { state: "failed" } };
      error = errText(e.message, server);
    }
  }

  function openDir(d, el) {
    if (!dopen.includes(d)) loadDir(d);
    steady(el, () => (dopen = toggle(dopen, d)));
  }

  function fold(k, el) {
    if (tree && tree.locked.includes(k) && !deep[k]) {
      loadDir(k);
      if (q) qshut = qshut.filter(x => x !== k);
      else if (!gopen.includes(k)) gopen = groupsOpen[server.id] = [...gopen, k];
      return;
    }
    steady(el, () => {
      if (q) qshut = toggle(qshut, k);
      else gopen = groupsOpen[server.id] = toggle(gopen, k);
    });
  }

  const keyOf = (fid, v) => `${fid}:${v.at}`;
  const prevOf = (list, v) => list[list.findIndex(x => x.at === v.at) + 1] || null;

  async function need(fid, list, v) {
    for (const x of [v, prevOf(list, v)]) {
      if (!x || typeof texts[keyOf(fid, x)] === "string") continue;
      const k = keyOf(fid, x);
      try {
        if ((await versionText(server, fid, x)) == null) lost = { ...lost, [k]: true };
      } catch (e) {
        lost = { ...lost, [k]: true };
      }
    }
  }

  function openSnap(fid, list, v, el) {
    const k = keyOf(fid, v);
    const opening = !vopen.includes(k);
    sure = null;
    steady(el, () => (vopen = toggle(vopen, k)));
    if (opening) need(fid, list, v);
  }

  async function remove(fid, v) {
    const k = keyOf(fid, v);
    if (sure !== k) return (sure = k);
    sure = null;
    try {
      await dropVersion(server, fid, v);
      vopen = vopen.filter(x => x !== k);
    } catch (e) {
      error = errText(e.message, server);
    }
  }

  function linesFor(f, fid, list, v, mode) {
    const mine = texts[keyOf(fid, v)];
    if (typeof mine !== "string") return null;
    if (mode === "now") return curOk(f.path) ? hunks(diffLines(mine, cur[f.path].text)) : null;
    const p = prevOf(list, v);
    if (!p) return diffLines("", mine).map(l => ({ ...l, k: " " }));
    const old = texts[keyOf(fid, p)];
    return typeof old === "string" ? hunks(diffLines(old, mine)) : null;
  }

  const factsOf = f => {
    const c = cur[f.path];
    const own = c && c.owner !== undefined ? `${c.owner}:${c.group}` : f.owner;
    return [
      [t("c.state"), f.state ? t(STATES[f.state]) : ""],
      [t("c.source"), f.user ? t("cf.mine") : t("cf.auto")],
      [t("c.fsize"), c && c.state === "ok" ? I.size(c.size) : f.state !== "absent" && f.path.startsWith("/") ? I.size(f.size) : ""],
      [t("cf.mode"), (c && c.mode) || f.mode || ""],
      [t("cf.owner"), own && own !== ":" ? own : ""],
      [t("cf.mtime"), f.mtime ? when(f.mtime * 1000) : ""],
    ];
  };
</script>

{#snippet panel(f)}
  {@const { fid, list } = versionsOf(server, f.path)}
  <div class="cfin cffile" data-path={f.path}>
    {#if split}
      <div class="cfhd"><b>{baseOf(f.path)}</b><span>{dirOf(f.path)}</span></div>
    {/if}
    <Facts pairs={factsOf(f)} />
    {#if f.state === "denied" && sudoOff(server)}<div class="cfoff" data-off={f.path}>{t("sd.off")}</div>{/if}
    {#if cur[f.path] && cur[f.path].via && f.state !== "denied"}<code class="cfvia" data-via={f.path}>{cur[f.path].via}</code>{/if}
    {#if (f.ok && f.path.startsWith("/")) || f.user}
      <div class="cfacts">
        {#if f.ok && f.path.startsWith("/")}<button type="button" class="btn btn-line btn-sm" data-edit={f.path} onclick={() => openEditor(server.id, f.path)}>{t("ed.edit")}</button>{/if}
        {#if f.user}<span class="btn-end"><button type="button" class="btn btn-danger btn-sm" data-drop={f.path} onclick={() => drop(ownerOf(f.path))}>{t("cf.remove")}</button></span>{/if}
      </div>
    {/if}
    {#if f.state !== "denied" || list.length}<div class="card-h cfsh"><h3>{t("cfs.feat")}</h3><span class="m cfvname">{list.length ? nSnaps(list.length) : ""}</span></div>{/if}
    {#if list.length}
      <ul class="cfv cfvers">
        {#each list as v (v.at)}
          {@const k = keyOf(fid, v)}
          {@const on = vopen.includes(k)}
          <li class="cfvrow" class:open={on} data-at={v.at}>
            <button type="button" class="vr" aria-expanded={on} onclick={e => openSnap(fid, list, v, e.currentTarget)}>
              <span class="vt">{when(v.at)}</span>
              <span class="vs">{SRC[v.src] ? t(SRC[v.src]) : ""}</span>
              <span class="vn">{I.size(v.n || 0)}</span>
            </button>
            {#if on}
              {@const lines = linesFor(f, fid, list, v, against)}
              {@const prev = prevOf(list, v)}
              <div class="det" in:unfold>
                <Facts pairs={[[t("cf.mode"), v.m], [t("cv.where"), v.gw ? t("cfs.synced") : t("cv.dev")]]} />
                <nav class="seg cfseg cfvd">
                  <button type="button" data-k="prev" class:on={against === "prev"} onclick={() => (against = "prev")}>{t("cfs.prev")}</button>
                  <button type="button" data-k="now" class:on={against === "now"} disabled={!curOk(f.path)} onclick={() => (against = "now")}>{t("cfs.now")}</button>
                </nav>
                {#if lines}
                  <div class="cfdiff" data-at={v.at} data-mode={against}>
                    {#each lines as l, i (i)}
                      {#if l.k === "…"}
                        <div class="cfl gap"><span class="ln"></span><span class="tx">{t("cf.lines", { n: l.n })}</span></div>
                      {:else}
                        <div class="cfl" class:add={l.k === "+"} class:del={l.k === "-"}><span class="ln">{l.k === "-" ? l.a : l.b}</span><span class="tx">{l.k === " " ? " " : l.k} {l.t}</span></div>
                      {/if}
                    {/each}
                  </div>
                {:else if lost[k] || (against === "prev" && prev && lost[keyOf(fid, prev)])}
                  <p class="cfaway">{t("cf.away")}</p>
                {/if}
                {#if typeof texts[k] === "string"}
                  <div class="cfacts">
                    <button type="button" class="btn btn-secondary btn-sm cfdl" onclick={() => downloadFile(f.path, texts[k])}>{t("app.download")}</button>
                    <button type="button" class="btn btn-line btn-sm cfopen" disabled={!curOk(f.path) || !f.path.startsWith("/")} onclick={() => openEditor(server.id, f.path, texts[k])}>{t("cv.open")}</button>
                    <span class="btn-end"><button type="button" class="btn btn-danger btn-sm cfdel" class:sure={sure === k} onclick={() => remove(fid, v)}>{sure === k ? t("cv.delok") : t("cv.del")}</button></span>
                  </div>
                {/if}
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {:else if f.state !== "denied"}
      <div class="cfnone cfvnone"><span>{t("cfs.none")}</span><small>{t("cfs.noned")}</small></div>
    {/if}
  </div>
{/snippet}

{#snippet dirHead(d)}
  {@const dd = deep[d]}
  {#if dd && dd.state === "ok"}
    <div class="cfdir" data-dir={d}>
      <code class="cfvia" data-via={d}>{dd.via}</code>
      {#if dd.more}<div class="cfcap">{t("cf.cap", { n: I.num(dd.bound) })}</div>{/if}
    </div>
  {:else if dd && dd.state !== "loading"}
    {@const st = STATES[dd.state] ? dd.state : "failed"}
    <div class="cfdir" data-dir={d}><span class="tag xs warn" data-state={st}>{t(STATES[st])}</span></div>
  {/if}
{/snippet}

{#snippet lockTag(d)}
  {@const dd = deep[d]}
  {#if dd && dd.state === "ok"}<span class="gn">{I.num(dd.files.length)}</span>{:else}{@const st = dd && STATES[dd.state] && dd.state !== "absent" ? dd.state : "unreadable"}<span class="tag xs warn" data-state={st}>{t(STATES[st])}</span>{/if}
{/snippet}

{#snippet row(f, sec)}
  {@const on = split ? pick === f.path : opened.includes(sec + f.path)}
  <li class="cfrow" class:open={on} data-path={f.path}>
    <button type="button" class="gr" aria-expanded={split ? undefined : on} aria-current={split && on ? "true" : undefined} onclick={e => choose(f, e.currentTarget, sec)}>
      <span class="nm"><span class="dir">{dirOf(f.path)}</span><span class="base">{baseOf(f.path)}</span></span>
      <span class="meta">
        {#if f.state}<span class="tag xs" class:warn={f.state !== "absent"} data-state={f.state}>{t(STATES[f.state])}</span>{/if}
        {#if f.n}<span class="cnt" data-n={f.n}>{nSnaps(f.n)}</span><span class="last">{brief(f.last)}</span>{/if}
      </span>
    </button>
    {#if on && !split}
      <div class="cfdrop" in:unfold>{@render panel(f)}</div>
    {/if}
  </li>
{/snippet}

<div class="mhead"><span id="cfsum">{summary}</span><span class="err" id="cferr">{error}</span></div>
{#if tree && tree.more}<div class="mhead cfcap" id="cfcap">{t("cf.cap", { n: I.num(tree.bound) })}</div>{/if}
{#if full}
  <div class="cflim" id="cflim" data-full={full}>
    <b>{t("cv.full")}</b>
    <span>{full === "files" ? t("cv.nfiles", { n: I.num(h.used.files), max: I.num(lim.files) }) : t("cv.of", { n: I.size(h.used.bytes), max: I.size(lim.bytes) })}</span>
    {#if LimitNote}<LimitNote {onplan} />{/if}
  </div>
{/if}
<div class="cfcols" class:wide={split} id="cfwatch">
  <section class="card mcard" id="cffilescard">
    <div class="card-h"><h3>{t("cf.files")}</h3><span class="m" id="cfcount">{tree ? (q ? (matches === 1 ? t("cf.m1") : t("cf.mn", { n: I.num(matches) })) : I.num(rows.length)) : ""}</span></div>
    <form class="cfadd" onsubmit={add}>
      <label class="field"><input id="cfpath" placeholder={t("cfs.path")} autocomplete="off" autocapitalize="off" spellcheck="false" bind:value={path} /></label>
      <button type="submit" class="btn btn-secondary btn-sm" id="cfadd">{t("cf.add")}</button>
    </form>
    {#if !tree}
      <ul class="cfw" aria-hidden="true">
        {#each [62, 48, 70, 40] as w, i (i)}<li class="cfsk"><i style="width:{w}%"></i><i style="width:{w / 2}%"></i></li>{/each}
      </ul>
    {:else if !rows.length && !tree.locked.length}
      <div class="cfempty" id="cfempty"><b>{t("cfs.empty")}</b><span>{t("cfs.emptyd")}</span></div>
    {:else}
      <div id="cflist">
        {#if pinned.length}
          <div class="cfsec" id="cfpin">{t("cf.pin")}</div>
          <ul class="cfw cfpins">
            {#each pinned as f (f.path)}{@render row(f, "p:")}{/each}
          </ul>
        {/if}
        {#if groups.length}
          <div class="cfsec" id="cfall">{t("cf.all")}</div>
          <ul class="cfw cftree" id="cftree">
            {#each groups as g (g.key)}
              {@const self = g.locked.includes(g.key)}
              {@const on = gOn(g.key) && (!self || !!deep[g.key])}
              {@const list = whole.includes(g.key) ? g.files : g.files.slice(0, PAGE)}
              <li class="cfgrp" class:open={on} data-group={g.key}>
                <button type="button" class="gh" aria-expanded={on} onclick={e => fold(g.key, e.currentTarget)}>
                  <span class="chev" class:turn={on}><Icon name="chevron" size={12} sw={2} /></span>
                  <span class="nm"><span class="dir">{g.key === "/" ? "" : dirOf(g.key)}</span><span class="base">{baseOf(g.key)}</span></span>
                  <span class="meta">
                    {#if self && !(deep[g.key] && deep[g.key].state === "ok")}{@render lockTag(g.key)}{:else}<span class="gn">{I.num(q ? g.files.length : g.all)}</span>{/if}
                  </span>
                </button>
                {#if on}
                  <div class="cfgin" in:unfold>
                    {#if self}{@render dirHead(g.key)}{/if}
                    <ul class="cfw">
                      {#each list as f (f.path)}{@render row(f, "t:")}{/each}
                      {#each g.locked.filter(d => d !== g.key && (!q || hit(d) || subOf(d).length)) as d (d)}
                        {@const lon = dopen.includes(d) && !!deep[d]}
                        <li class="cfrow cflock" class:open={lon} data-path={d}>
                          <button type="button" class="gr" aria-expanded={lon} onclick={e => openDir(d, e.currentTarget)}>
                            <span class="nm"><span class="dir">{dirOf(d)}</span><span class="base">{baseOf(d)}/</span></span>
                            <span class="meta">{@render lockTag(d)}</span>
                          </button>
                          {#if lon}
                            <div class="cfdrop cfsubd" in:unfold>
                              {@render dirHead(d)}
                              <ul class="cfw">{#each subOf(d) as f (f.path)}{@render row(f, "d:")}{/each}</ul>
                            </div>
                          {/if}
                        </li>
                      {/each}
                    </ul>
                    {#if g.files.length > list.length}<div class="cfmorebar"><button type="button" class="btn btn-secondary btn-sm cfwhole" onclick={() => (whole = [...whole, g.key])}>{t("more.all", { n: I.num(g.files.length) })}</button></div>{/if}
                  </div>
                {/if}
              </li>
            {/each}
          </ul>
        {/if}
      </div>
      {#if q && !matches}<p class="none">{t("more.none")}</p>{/if}
    {/if}
  </section>
  {#if split}
    <section class="card mcard cfside" id="cfverscard">
      {#if picked}
        {#key picked.path}{@render panel(picked)}{/key}
      {:else}
        <p class="none">{t("cv.none")}</p>
      {/if}
    </section>
  {/if}
</div>

<style>
  .cflim { display: flex; flex-wrap: wrap; align-items: baseline; gap: 4px 14px; padding: 12px 14px; background: var(--surface); font-size: var(--text-data); }
  .cflim b { color: var(--warn); font-weight: 600; }
  .cflim span { color: var(--ink-2); }
  .cfcols { display: grid; grid-template-columns: minmax(0, 1fr); gap: 6px; align-items: start; }
  .cfcols.wide { grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr); }
  .cfside { position: sticky; top: 12px; max-height: calc(100vh - 24px); overflow: auto; overscroll-behavior: contain; }
  .mcard > .card-h { padding-left: 8px; padding-right: 8px; }
  .cfadd { display: flex; gap: 8px; margin: 2px 8px 8px; }
  .cfadd .field { flex: 1; min-width: 0; }
  .cfadd .field input { font: 400 13px var(--font-ui); }
  .cfadd .btn { height: 36px; }
  .cfw, .cfv { list-style: none; margin: 0; padding: 0; }
  .cfsec { padding: 14px 8px 6px; font-size: var(--text-label); font-weight: 600; color: var(--ink-3); letter-spacing: 0.02em; }
  .cfgrp { border-top: 1px solid var(--rule); }
  .gh { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 48px; padding: 6px 8px; border: 0; border-radius: 0; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .gh:disabled { cursor: default; opacity: 1; }
  .gh .nm { grid-template-areas: "base" "dir"; }
  .gh .gn { color: var(--ink-2); font-size: var(--text-data); }
  .chev { flex: none; display: inline-flex; color: var(--ink-3); transition: transform var(--dur) var(--ease); }
  .chev.turn { transform: rotate(90deg); }
  .gh:disabled .chev { visibility: hidden; }
  :global(html[data-motion="reduce"]) .chev { transition: none; }
  .cfgin { overflow: hidden; }
  .cfgin > .cfw { margin-left: 22px; }
  .cfgin .cfrow { content-visibility: auto; contain-intrinsic-size: auto 52px; }
  .cfgin .cfrow.open { content-visibility: visible; }
  .cfdir { padding: 4px 8px 10px 30px; }
  .cfsubd > .cfdir { padding-left: 8px; }
  .cfvia { display: block; margin-top: 10px; padding: 8px 10px; background: var(--surface); font: 500 12.5px/1.5 var(--font-mono); white-space: nowrap; overflow-x: auto; overscroll-behavior-x: contain; scrollbar-width: none; user-select: text; -webkit-user-select: text; }
  .cfvia::-webkit-scrollbar { display: none; }
  .cfdir .cfvia { margin-top: 0; }
  .cfoff { margin-top: 10px; color: var(--ink-2); font-size: var(--text-label); }
  .cfdir .cfcap { margin-top: 6px; font-size: var(--text-label); }
  .cfsubd > .cfw { margin-left: 14px; }
  .cfmorebar { display: flex; padding: 8px 8px 10px 30px; border-top: 1px solid var(--rule); }
  .cfcap { color: var(--warn); }
  @media (hover: hover) {
    .gh:not(:disabled):hover { background: var(--fill); }
  }
  .cfrow, .cfvrow, .cfsk { border-top: 1px solid var(--rule); }
  .gr, .vr { display: flex; align-items: center; gap: 12px; width: 100%; min-height: 52px; padding: 7px 8px; border: 0; border-radius: 0; background: none; color: inherit; font: inherit; text-align: left; cursor: pointer; transition: background var(--dur-fast) var(--ease); }
  .open > .gr, .open > .vr { background: var(--fill); }
  @media (hover: hover) {
    .gr:hover, .vr:hover { background: var(--fill); }
  }
  .nm { flex: 1; min-width: 0; display: grid; grid-template-areas: "base" "dir"; row-gap: 3px; }
  .base { grid-area: base; font-size: var(--text-data); font-weight: 600; color: var(--ink); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .dir { grid-area: dir; font-size: var(--text-label); color: var(--ink-3); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }
  .meta { flex: none; display: grid; justify-items: end; row-gap: 3px; font-size: var(--text-label); color: var(--ink-3); white-space: nowrap; font-variant-numeric: tabular-nums; }
  .meta .cnt { color: var(--ink-2); font-size: var(--text-data); }
  .tag.warn { background: var(--warn-soft); color: var(--warn); }
  .cfdrop { background: var(--fill); }
  .cfin { padding: 10px 8px 14px; }
  .cfside .cfin { padding: 0 8px; }
  .cfhd { display: grid; gap: 3px; margin-bottom: 14px; }
  .cfhd b { font-size: var(--text-lede); font-weight: 600; overflow-wrap: anywhere; }
  .cfhd span { font-size: var(--text-label); color: var(--ink-3); overflow-wrap: anywhere; }
  .cfacts { display: flex; flex-wrap: wrap; align-items: center; gap: 8px; margin-top: 12px; }
  .cfin > .cfsh { margin-top: 20px; }
  .cfv { background: var(--surface); }
  .cfside .cfv { background: none; }
  .vr { min-height: 44px; gap: 10px; padding: 6px 8px; }
  .cfvrow:first-child { border-top: 0; }
  .vt { flex: 1; min-width: 0; font-size: var(--text-data); white-space: nowrap; overflow: hidden; text-overflow: ellipsis; font-variant-numeric: tabular-nums; }
  .vs { font-size: var(--text-label); color: var(--ink-3); white-space: nowrap; }
  .vn { width: 64px; text-align: right; font-size: var(--text-label); color: var(--ink-3); white-space: nowrap; font-variant-numeric: tabular-nums; }
  .det { padding: 10px 8px 14px; background: var(--fill); user-select: text; -webkit-user-select: text; }
  .cfnone { display: grid; gap: 3px; margin: 6px 0 0; font-size: var(--text-data); color: var(--ink-2); }
  .cfnone small { font-size: var(--text-label); color: var(--ink-3); }
  .cfempty { display: grid; gap: 4px; margin: 22px 8px 18px; }
  .cfempty b { font-size: var(--text-data); font-weight: 600; }
  .cfempty span { font-size: var(--text-label); color: var(--ink-3); }
  .cfsk { display: grid; gap: 8px; align-content: center; height: 52px; padding: 0 8px; }
  .cfsk i { display: block; height: 10px; background: var(--fill-strong); animation: sk-pulse 1500ms ease-in-out infinite; }
  :global(html[data-motion="reduce"]) .cfsk i { animation: none; }
  .cfdel.sure { color: var(--down); border-color: var(--down); }
  .cfseg { margin-top: 12px; }
  .cfdiff { margin-top: 12px; padding: 8px 0; max-height: min(56vh, 520px); overflow: auto; background: var(--surface); font: 400 12px/1.5 var(--font-mono); user-select: text; -webkit-user-select: text; }
  .cfl { display: grid; grid-template-columns: 44px minmax(0, 1fr); }
  .cfl .ln { padding-right: 10px; text-align: right; color: var(--ink-3); user-select: none; -webkit-user-select: none; }
  .cfl .tx { white-space: pre-wrap; overflow-wrap: anywhere; padding-right: 10px; }
  .cfl.add .tx { color: var(--ok); }
  .cfl.del .tx { color: var(--down); }
  .cfl.gap .tx { color: var(--ink-3); }
  .cfaway { margin: 12px 0 0; color: var(--ink-3); font-size: var(--text-label); }
  @media (max-width: 700px) {
    .cfadd .field input { font-size: 16px; }
    .cfadd .btn { height: 44px; }
    .gr { min-height: 58px; }
    .cfsk { height: 58px; }
    .gh { min-height: 52px; }
    .cfgin > .cfw { margin-left: 14px; }
    .cfgin > .cfdir { padding-left: 22px; }
    .vr { min-height: 48px; }
    .cfl { grid-template-columns: 34px minmax(0, 1fr); }
  }
</style>
