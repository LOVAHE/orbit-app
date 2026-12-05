<script>
  import { flagFont } from "../lib/flags.js";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { cssVar, enc, hex, isMobile, loadAsset } from "../lib/util.js";
  import { loc, t } from "../lib/i18n.svelte.js";
  import { rise } from "./motion.js";
  import xtermJs from "../../../design/vendor/xterm/xterm.js?url";
  import xtermCss from "../../../design/vendor/xterm/xterm.css?url";
  import fitJs from "../../../design/vendor/xterm/addon-fit.js?url";
  import { copyText, haptic } from "../lib/shell.js";
  import { api } from "../lib/util.js";
  import { app, data } from "../lib/store.svelte.js";
  import { kit, termPrefs, setTerm, dropSnippet } from "../lib/termkit.svelte.js";
  import { schemeOf } from "../lib/termthemes.js";
  import { toolsFrom } from "../lib/cmdlib.js";
  import { build, rank, nextAfter, printable, words } from "../lib/suggest.js";
  import { holder } from "../lib/termhold.js";
  import { Line, looksLikePrompt, narrowTyped } from "../lib/termline.js";
  import TermKit from "./TermKit.svelte";

  let { server, command = null, title = "", onback } = $props();
  const LIGHT = {
    black: "#24292f", red: "#cf222e", green: "#116329", yellow: "#7d4e00", blue: "#0969da", magenta: "#8250df", cyan: "#1b7c83", white: "#6e7781",
    brightBlack: "#57606a", brightRed: "#a40e26", brightGreen: "#1a7f37", brightYellow: "#633c01", brightBlue: "#218bff", brightMagenta: "#a475f9", brightCyan: "#3192aa", brightWhite: "#6e7781",
  };
  const NAMES = ["black", "red", "green", "yellow", "blue", "magenta", "cyan", "white", "brightBlack", "brightRed", "brightGreen", "brightYellow", "brightBlue", "brightMagenta", "brightCyan", "brightWhite"];

  function palette(theme) {
    const out = NAMES.map(n => theme[n]);
    const step = [0, 95, 135, 175, 215, 255];
    for (let i = 0; i < 216; i++) out.push(`rgb(${step[Math.floor(i / 36)]},${step[Math.floor(i / 6) % 6]},${step[i % 6]})`);
    for (let i = 0; i < 24; i++) out.push(`rgb(${8 + i * 10},${8 + i * 10},${8 + i * 10})`);
    return out;
  }

  function steadyDim(theme) {
    const css = palette(theme).map((c, i) => `.tdim .xterm-rows .xterm-fg-${i}.xterm-dim{color:color-mix(in srgb,${c} 72%,transparent)!important}`);
    css.push(`.tdim .xterm-rows .xterm-dim:not([class*="xterm-fg-"]):not([style*="color"]){color:color-mix(in srgb,${theme.foreground} 72%,transparent)!important}`);
    const el = document.createElement("style");
    el.textContent = css.join("");
    document.head.appendChild(el);
    return el;
  }
  const copy = () => {
    const text = term.hasSelection() ? term.getSelection() : String(window.getSelection() || "") || screenText();
    if (text) copyText(text);
  };
  const paste = () => navigator.clipboard && navigator.clipboard.readText().then(text => text && term.paste(text), () => {});
  function screenText() {
    const b = term.buffer.active;
    const rows = [];
    for (let i = b.viewportY; i < b.viewportY + term.rows; i++) rows.push(b.getLine(i) ? b.getLine(i).translateToString(true) : "");
    return rows.join("\n").replace(/\n+$/, "");
  }
  const KEYS = [["Esc", "\x1b"], ["Tab", "\t"], ["Ctrl", null], ["Alt", "alt"], ["↑", "Up"], ["↓", "Down"], ["←", "Left"], ["→", "Right"], ["/", "/"], ["-", "-"], ["|", "|"], ["~", "~"]];
  const SEQ = { F1: "\x1bOP", F2: "\x1bOQ", F3: "\x1bOR", F4: "\x1bOS", F5: "\x1b[15~", F6: "\x1b[17~", F7: "\x1b[18~", F8: "\x1b[19~", F9: "\x1b[20~", F10: "\x1b[21~", F11: "\x1b[23~", F12: "\x1b[24~", PgUp: "\x1b[5~", PgDn: "\x1b[6~", Ins: "\x1b[2~", Del: "\x1b[3~" };
  const CUR = { Up: "A", Down: "B", Right: "C", Left: "D", Home: "H", End: "F" };
  const BEAT_MS = 30000;
  let box;
  let wrap;
  let chips;
  let state = $state("idle");
  let ctrl = $state(false);
  let alt = $state(false);
  let pane = $state(false);
  let paneH = $state(300);
  let sugg = $state([]);
  let typed = $state("");
  let ready = $state(false);
  let term = null;
  let ws = null;
  let fit = null;
  let orbit = null;
  let light = false;
  let model = null;
  let asked = false;
  let pasting = false;
  const mac = /Mac|iPhone|iPad/.test((navigator.userAgentData && navigator.userAgentData.platform) || navigator.platform || "");
  let base = 13;
  let shownFont = "";
  let shownStrip = false;
  const line = new Line();
  const sugOn = () => termPrefs().suggest;

  function send(d) {
    if (!ws || ws.readyState !== 1) return false;
    ws.send(enc(d));
    return true;
  }

  function seqOf(name) {
    if (CUR[name]) return (term && term.modes.applicationCursorKeysMode ? "\x1bO" : "\x1b[") + CUR[name];
    if (SEQ[name]) return SEQ[name];
    if (name.startsWith("C-")) return String.fromCharCode(name.charCodeAt(2) & 31);
    return name;
  }

  function input(d, typed = false) {
    if (typed && termPrefs().wide && term && term.buffer.active.type === "normal") {
      const quote = line.text != null ? words(line.text).quote : "";
      if (!quote) qst.wide = false;
      qst.unknown = line.text == null;
      d = narrowTyped(d, loc.I.lang, quote, qst);
    }
    if (send(d)) line.input(d);
    else line.reset();
    refresh();
  }

  const qst = { wide: false, unknown: false };

  function latched(d) {
    if (d.length !== 1 && d[0] !== "\x1b") return d;
    if (ctrl && d.length === 1) d = String.fromCharCode(d.toUpperCase().charCodeAt(0) & 31);
    if (alt) d = "\x1b" + d;
    ctrl = alt = false;
    return d;
  }

  function typeText(text) {
    const parts = text.replace(/\r\n?/g, "\n").split("\n");
    parts.forEach((p, i) => {
      if (p) input(p);
      if (i < parts.length - 1) input("\r");
    });
  }

  function refresh() {
    let next = [];
    const alternate = term && term.buffer.active.type === "alternate";
    if (model && sugOn() && !alternate && line.text !== null) next = line.text === "" ? (line.after ? nextAfter(model, line.done) : []) : rank(model, line.text);
    typed = line.text || "";
    sugg = next;
    if (chips) chips.scrollLeft = 0;
  }

  function accept(i) {
    const c = sugg[i];
    if (!c) return;
    const cur = line.text || "";
    const want = cur.match(/^\s*/)[0] + printable(c.text);
    input(want.startsWith(cur) ? want.slice(cur.length) : "\x15" + want);
    haptic("tick");
    if (!pane) term && term.focus();
  }

  function dismiss() {
    sugg = [];
    if (!pane) term && term.focus();
  }

  function afterWrite() {
    if (!term) return;
    const b = term.buffer.active;
    if (line.wait && !line.ahead && b.type === "normal") {
      const row = b.getLine(b.baseY + b.cursorY);
      if (row && looksLikePrompt(row.translateToString(false, 0, b.cursorX)) && line.prompt()) refresh();
    }
  }

  async function loadHistory() {
    if (asked) return;
    asked = true;
    let lines = [];
    let tools = [];
    try {
      const r = await api("/view", { id: server.id, kind: "history" });
      lines = Array.isArray(r.lines) ? r.lines : [];
      tools = Array.isArray(r.tools) ? r.tools : [];
    } catch (e) {}
    if (!term || !sugOn()) {
      asked = false;
      return;
    }
    const D = data.get(server.id);
    const have = toolsFrom(D && D.snap);
    for (const x of tools) have.add(x);
    model = build(lines, have);
    lines = null;
    refresh();
  }

  function themeOf(s) {
    if (s.theme === "orbit") return { ...orbit };
    const th = schemeOf(s.theme).theme;
    return { ...th, selectionBackground: th.foreground + "55" };
  }

  function applyPrefs(s) {
    if (!term) return;
    const th = themeOf(s);
    term.options.theme = th;
    term.options.minimumContrastRatio = s.theme === "orbit" ? 6 : 1;
    box.classList.toggle("tdim", s.theme === "orbit" && light);
    box.style.background = s.theme === "orbit" ? "" : th.background;
    term.options.cursorStyle = s.cursor;
    term.options.cursorBlink = s.blink;
    const font = [s.size || base, s.spacing, s.height].join();
    const strip = !!s.suggest;
    if (font !== shownFont || strip !== shownStrip) {
      shownFont = font;
      shownStrip = strip;
      term.options.fontSize = s.size || base;
      term.options.letterSpacing = s.spacing;
      term.options.lineHeight = s.height;
      try {
        fit.fit();
      } catch (e) {}
    }
    if (!s.suggest) sugg = [];
  }

  $effect(() => {
    const s = termPrefs();
    if (!ready) return;
    applyPrefs(s);
    if (s.suggest && state === "ok") loadHistory();
    else if (!s.suggest) {
      model = null;
      asked = false;
    }
  });

  function openPane() {
    const vv = window.visualViewport;
    const kb = vv ? Math.round(innerHeight - vv.height) : 0;
    paneH = kb > 120 ? kb : 300;
    pane = true;
    if (term) term.blur();
    if (document.activeElement && document.activeElement.blur) document.activeElement.blur();
    requestAnimationFrame(size);
  }

  function closePane() {
    pane = false;
    requestAnimationFrame(size);
    term && term.focus();
  }

  function cursorPad(el) {
    let x = 0;
    let y = 0;
    let id = null;
    const STEP = 14;
    const down = e => {
      e.preventDefault();
      id = e.pointerId;
      x = e.clientX;
      y = e.clientY;
      try {
        el.setPointerCapture(id);
      } catch (err) {}
      el.classList.add("on");
    };
    const move = e => {
      if (e.pointerId !== id) return;
      let dx = e.clientX - x;
      let dy = e.clientY - y;
      while (Math.abs(dx) >= STEP || Math.abs(dy) >= STEP) {
        if (Math.abs(dx) >= Math.abs(dy)) {
          input(seqOf(dx > 0 ? "Right" : "Left"));
          x += Math.sign(dx) * STEP;
        } else {
          input(seqOf(dy > 0 ? "Down" : "Up"));
          y += Math.sign(dy) * STEP;
        }
        haptic("tick");
        dx = e.clientX - x;
        dy = e.clientY - y;
      }
    };
    const up = e => {
      if (e.pointerId !== id) return;
      id = null;
      el.classList.remove("on");
    };
    el.addEventListener("pointerdown", down);
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
    return () => {
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
    };
  }

  const ctl = {
    server,
    get orbit() {
      return orbit;
    },
    get baseSize() {
      return base;
    },
    key: name => {
      input(seqOf(name));
      if (!pane) term && term.focus();
    },
    type: text => {
      typeText(text);
      if (!pane) term && term.focus();
    },
  };

  function fingerScroll(el) {
    let y = 0;
    let rest = 0;
    let speed = 0;
    let at = 0;
    let began = 0;
    let moving = false;
    let frame = 0;
    const rowHeight = () => {
      const screen = el.querySelector(".xterm-screen");
      return screen && term.rows ? screen.clientHeight / term.rows : 17;
    };
    const move = dy => {
      rest += dy;
      const n = Math.trunc(rest / rowHeight());
      if (!n) return;
      rest -= n * rowHeight();
      if (term.buffer.active.type === "alternate") send((n > 0 ? "\x1b[A" : "\x1b[B").repeat(Math.min(Math.abs(n), 12)));
      else term.scrollLines(-n);
    };
    const glide = () => {
      speed *= 0.94;
      if (Math.abs(speed) < 0.03) return;
      move(speed * 16);
      frame = requestAnimationFrame(glide);
    };
    const down = e => {
      cancelAnimationFrame(frame);
      if (e.touches.length !== 1) return;
      y = e.touches[0].clientY;
      rest = 0;
      speed = 0;
      at = began = e.timeStamp;
      moving = false;
    };
    const drag = e => {
      if (e.touches.length !== 1 || !term) return;
      const now = e.touches[0].clientY;
      const dy = now - y;
      if (!moving && (e.timeStamp - began > 450 || Math.abs(dy) < 4)) return;
      moving = true;
      e.preventDefault();
      e.stopPropagation();
      y = now;
      move(dy);
      const dt = e.timeStamp - at;
      at = e.timeStamp;
      if (dt > 0) speed = 0.7 * (dy / dt) + 0.3 * speed;
    };
    const up = e => {
      if (!moving) return;
      moving = false;
      if (e.timeStamp - at < 80) frame = requestAnimationFrame(glide);
    };
    el.addEventListener("touchstart", down, { capture: true, passive: true });
    el.addEventListener("touchmove", drag, { capture: true, passive: false });
    el.addEventListener("touchend", up, { capture: true, passive: true });
    el.addEventListener("touchcancel", up, { capture: true, passive: true });
    return () => {
      cancelAnimationFrame(frame);
      el.removeEventListener("touchstart", down, { capture: true });
      el.removeEventListener("touchmove", drag, { capture: true });
      el.removeEventListener("touchend", up, { capture: true });
      el.removeEventListener("touchcancel", up, { capture: true });
    };
  }

  function start() {
    const mine = (ws = new WebSocket((location.protocol === "https:" ? "wss://" : "ws://") + location.host + "/api/term/" + encodeURIComponent(server.id)));
    let beat = 0;
    const hold = holder(b => term.write(b, afterWrite));
    mine.binaryType = "arraybuffer";
    mine.onopen = () => {
      mine.send(JSON.stringify({ cols: term.cols, rows: term.rows, command }));
      beat = setInterval(() => mine.readyState === 1 && mine.send('{"hb":1}'), (window.__orbitE2E && +window.__orbitTermBeat) || BEAT_MS);
      state = "ok";
      line.reset();
      refresh();
      if (!pane) term.focus();
      if (sugOn()) loadHistory();
    };
    mine.onmessage = ev => {
      if (typeof ev.data !== "string") return hold.push(new Uint8Array(ev.data));
      hold.flush();
      let m = {};
      try {
        m = JSON.parse(ev.data);
      } catch (e) {}
      if (m.closed === "sudo_off") term.write(`\r\n${t("sd.off")}\r\n`);
      if (m.closed) mine.close();
    };
    mine.onclose = () => {
      clearInterval(beat);
      hold.flush();
      if (ws !== mine) return;
      state = "down";
      line.reset();
      refresh();
    };
  }

  function size() {
    if (!wrap) return;
    wrap.style.height = (window.visualViewport ? visualViewport.height : innerHeight) + "px";
    try {
      fit.fit();
    } catch (e) {}
  }

  function tap(seq) {
    if (seq == null) ctrl = !ctrl;
    else if (seq === "alt") alt = !alt;
    else input(latched(seqOf(seq)));
    if (!pane) term && term.focus();
  }

  onMount(() => {
    let gone = false;
    let dimStyle = null;
    const unscroll = fingerScroll(box);
    const unpad = cursorPad(wrap.querySelector("#tpad"));
    kit.ctl = ctl;
    (async () => {
      await Promise.all([loadAsset(xtermCss), loadAsset(xtermJs)]);
      await loadAsset(fitJs);
      if (gone) return;
      light = window.OrbitAccent.getTheme() !== "dark";
      base = isMobile() ? 12 : 13;
      orbit = { background: hex(cssVar("--surface")), foreground: hex(cssVar("--ink")), cursor: hex(cssVar("--accent")), cursorAccent: hex(cssVar("--surface")), selectionBackground: hex(cssVar("--fill-heavy")), ...(light ? LIGHT : {}) };
      const s = termPrefs();
      shownFont = [s.size || base, s.spacing, s.height].join();
      shownStrip = !!s.suggest;
      term = new window.Terminal({
        fontFamily: flagFont() + '"JetBrains Mono", ui-monospace, monospace', fontSize: s.size || base, letterSpacing: s.spacing, lineHeight: s.height, cursorStyle: s.cursor, cursorBlink: s.blink, scrollback: 5000, minimumContrastRatio: s.theme === "orbit" ? 6 : 1,
        theme: themeOf(s),
      });
      fit = new window.FitAddon.FitAddon();
      term.loadAddon(fit);
      term.open(box);
      if (light) dimStyle = steadyDim(orbit);
      applyPrefs(s);
      term.attachCustomKeyEventHandler(e => {
        if (e.type === "keydown" && e.altKey && !e.ctrlKey && !e.metaKey && /^Digit[1-6]$/.test(e.code) && e.key === e.code.slice(5) && sugg.length >= +e.code.slice(5)) {
          accept(+e.code.slice(5) - 1);
          e.preventDefault();
          return false;
        }
        if (e.type !== "keydown" || !(e.ctrlKey || e.metaKey)) return true;
        const k = e.key.toLowerCase();
        if (k === "v") return false;
        if (k === "c" && (term.hasSelection() || e.shiftKey)) {
          copy();
          e.preventDefault();
          return false;
        }
        return true;
      });
      const rawPaste = term.paste.bind(term);
      term.paste = text => {
        pasting = true;
        try {
          rawPaste(text);
        } finally {
          pasting = false;
        }
      };
      box.addEventListener("paste", () => {
        pasting = true;
        setTimeout(() => (pasting = false));
      }, true);
      term.onData(d => input(d.length === 1 ? latched(d) : d, !pasting));
      term.buffer.onBufferChange(() => refresh());
      term.textarea && term.textarea.addEventListener("focus", () => {
        if (pane) {
          pane = false;
          requestAnimationFrame(size);
        }
      });
      if (window.__orbitE2E) window.__orbitTermKit = { build, rank, nextAfter, line, setTerm, dropSnippet, close: () => ws && ws.close(), model: () => model, list: () => sugg.map(c => ({ ...c })) };
      term.onResize(({ cols, rows }) => ws && ws.readyState === 1 && ws.send(JSON.stringify({ resize: [cols, rows] })));
      window.__orbitTerm = term;
      ready = true;
      size();
      start();
    })();
    addEventListener("resize", size);
    if (window.visualViewport) visualViewport.addEventListener("resize", size);
    return () => {
      gone = true;
      unscroll();
      unpad();
      if (kit.ctl === ctl) kit.ctl = null;
      if (app.sheet && app.sheet.kind === "termkit") app.sheet = null;
      model = null;
      sugg = [];
      if (window.__orbitTermKit) window.__orbitTermKit = null;
      if (dimStyle) dimStyle.remove();
      removeEventListener("resize", size);
      if (window.visualViewport) visualViewport.removeEventListener("resize", size);
      const w = ws;
      ws = null;
      try {
        w && w.close();
      } catch (e) {}
      if (term) term.dispose();
      window.__orbitTerm = null;
    };
  });
</script>

<div class="wrap twrap" id="twrap" bind:this={wrap} in:rise>
  <header class="top">
    <button type="button" class="bkbtn" id="tback" onclick={onback}><Icon name="arrowLeft" size={16} /></button>
    <div class="idb">
      <div class="l1"><i class="dot {state}" id="tdot"></i><h1>{server.name || server.host}</h1></div>
      <div class="facts">{title || t("shell")} · {server.user}@{server.host}</div>
    </div>
    <button type="button" class="bkbtn tkitm" id="tkitm" class:on={pane} aria-label={t("tk.kit")} aria-expanded={pane} onpointerdown={e => e.preventDefault()} onclick={() => (pane ? closePane() : openPane())}><Icon name="gear" size={16} /></button>
    <div class="act">
      <button type="button" class="btn btn-line btn-sm" id="tkitbtn" onclick={() => (app.sheet = app.sheet && app.sheet.kind === "termkit" ? null : { kind: "termkit", id: server.id })}>{t("tk.kit")}</button>
      {#if state === "down"}<button type="button" class="btn btn-line btn-sm" id="tre" onclick={start}>{t("m.reconnect")}</button>{/if}
    </div>
  </header>
  <div class="tstage">
    <div class="tbox" id="tbox" bind:this={box}></div>
    {#if termPrefs().suggest}
      <div class="tsug" id="tsug" role="toolbar" aria-label={t("tk.sugs")}>
        <div class="tschips" bind:this={chips}>
          {#each sugg as c, i (c.text)}
            {@const full = typed.match(/^\s*/)[0] + c.text}
            {@const own = full.startsWith(typed)}
            <button type="button" class="tsrow" tabindex="-1" data-i={i} data-src={c.src} title={t(c.src === "history" ? "tk.hist" : "tk.lib")} onpointerdown={e => e.preventDefault()} onclick={() => accept(i)}>
              {#if !mac}<kbd class="tskey">{i + 1}</kbd>{/if}
              <span class="tst"><span>{own ? typed.trimStart() : ""}</span><b>{own ? full.slice(typed.length) : c.text}</b></span>
            </button>
          {/each}
        </div>
        {#if sugg.length}<button type="button" class="tsx" id="tsug-x" tabindex="-1" aria-label={t("tk.dismiss")} onpointerdown={e => e.preventDefault()} onclick={dismiss}><Icon name="x" size={14} sw={2} /></button>{/if}
      </div>
    {/if}
  </div>
  <div class="tkeys" id="tkeys">
    <button type="button" tabindex="-1" id="tpanel" class:on={pane} aria-label={t(pane ? "tk.kbd" : "tk.kit")} aria-expanded={pane} onpointerdown={e => e.preventDefault()} onclick={() => (pane ? closePane() : openPane())}><Icon name={pane ? "keyboard" : "grid"} size={16} /></button>
    <button type="button" tabindex="-1" id="tcopy" onpointerdown={e => e.preventDefault()} onclick={copy}>{t("app.copy")}</button>
    <button type="button" tabindex="-1" id="tpaste" onpointerdown={e => e.preventDefault()} onclick={() => { paste(); if (!pane) term && term.focus(); }}>{t("app.paste")}</button>
    {#each KEYS as [k, seq]}
      <button type="button" class:on={(seq == null && ctrl) || (seq === "alt" && alt)} tabindex="-1" data-k={k} onpointerdown={e => e.preventDefault()} onclick={() => tap(seq)}>{k}</button>
      {#if seq === "Right"}<span class="tpad" id="tpad" role="button" aria-label={t("tk.pad")}><i></i></span>{/if}
    {/each}
  </div>
  {#if pane}<div class="tpane" id="tpane" style="height:{paneH}px"><TermKit {ctl} /></div>{/if}
</div>
