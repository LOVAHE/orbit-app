<script>
  import { flagFont } from "../lib/flags.js";
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { cssVar, enc, hex, isMobile, loadAsset } from "../lib/util.js";
  import { t } from "../lib/i18n.svelte.js";
  import { rise } from "./motion.js";
  import xtermJs from "../../../design/vendor/xterm/xterm.js?url";
  import xtermCss from "../../../design/vendor/xterm/xterm.css?url";
  import fitJs from "../../../design/vendor/xterm/addon-fit.js?url";
  import { copyText } from "../lib/shell.js";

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
  const KEYS = [["Esc", "\x1b"], ["Tab", "\t"], ["Ctrl", null], ["↑", "\x1b[A"], ["↓", "\x1b[B"], ["←", "\x1b[D"], ["→", "\x1b[C"], ["/", "/"], ["-", "-"], ["|", "|"], ["~", "~"]];
  let box;
  let wrap;
  let state = $state("idle");
  let ctrl = $state(false);
  let term = null;
  let ws = null;
  let fit = null;

  const send = d => ws && ws.readyState === 1 && ws.send(enc(d));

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
    mine.binaryType = "arraybuffer";
    mine.onopen = () => {
      mine.send(JSON.stringify({ cols: term.cols, rows: term.rows, command }));
      state = "ok";
      term.focus();
    };
    mine.onmessage = ev => {
      if (typeof ev.data !== "string") return term.write(new Uint8Array(ev.data));
      let m = {};
      try {
        m = JSON.parse(ev.data);
      } catch (e) {}
      if (m.closed === "sudo_off") term.write(`\r\n${t("sd.off")}\r\n`);
      if (m.closed) mine.close();
    };
    mine.onclose = () => {
      if (ws === mine) state = "down";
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
    else send(seq);
    term && term.focus();
  }

  onMount(() => {
    let gone = false;
    let dimStyle = null;
    const unscroll = fingerScroll(box);
    (async () => {
      await Promise.all([loadAsset(xtermCss), loadAsset(xtermJs)]);
      await loadAsset(fitJs);
      if (gone) return;
      const light = window.OrbitAccent.getTheme() !== "dark";
      term = new window.Terminal({
        fontFamily: flagFont() + '"JetBrains Mono", ui-monospace, monospace', fontSize: isMobile() ? 12 : 13, cursorBlink: true, scrollback: 5000, minimumContrastRatio: 6,
        theme: { background: hex(cssVar("--surface")), foreground: hex(cssVar("--ink")), cursor: hex(cssVar("--accent")), cursorAccent: hex(cssVar("--surface")), selectionBackground: hex(cssVar("--fill-heavy")), ...(light ? LIGHT : {}) },
      });
      fit = new window.FitAddon.FitAddon();
      term.loadAddon(fit);
      term.open(box);
      if (light) {
        box.classList.add("tdim");
        dimStyle = steadyDim(term.options.theme);
      }
      term.attachCustomKeyEventHandler(e => {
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
      term.onData(d => {
        if (ctrl && d.length === 1) {
          d = String.fromCharCode(d.toUpperCase().charCodeAt(0) & 31);
          ctrl = false;
        }
        send(d);
      });
      term.onResize(({ cols, rows }) => ws && ws.readyState === 1 && ws.send(JSON.stringify({ resize: [cols, rows] })));
      window.__orbitTerm = term;
      size();
      start();
    })();
    addEventListener("resize", size);
    if (window.visualViewport) visualViewport.addEventListener("resize", size);
    return () => {
      gone = true;
      unscroll();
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
    <div class="act">{#if state === "down"}<button type="button" class="btn btn-line btn-sm" id="tre" onclick={start}>{t("m.reconnect")}</button>{/if}</div>
  </header>
  <div class="tbox" id="tbox" bind:this={box}></div>
  <div class="tkeys" id="tkeys">
    <button type="button" tabindex="-1" id="tcopy" onpointerdown={e => e.preventDefault()} onclick={copy}>{t("app.copy")}</button>
    <button type="button" tabindex="-1" id="tpaste" onpointerdown={e => e.preventDefault()} onclick={() => { paste(); term && term.focus(); }}>{t("app.paste")}</button>
    {#each KEYS as [k, seq]}<button type="button" class:on={seq == null && ctrl} tabindex="-1" onpointerdown={e => e.preventDefault()} onclick={() => tap(seq)}>{k}</button>{/each}
  </div>
</div>
