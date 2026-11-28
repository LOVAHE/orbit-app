const FENCE = /^ {0,3}(`{3,}|~{3,})[ \t]*([^\s`]*)[^`]*$/;
const HEAD = /^ {0,3}(#{1,6})(?:[ \t]+(.*?))?(?:[ \t]+#+)?[ \t]*$/;
const RULE = /^ {0,3}([-*_])(?:[ \t]*\1){2,}[ \t]*$/;
const QUOTE = /^ {0,3}> ?(.*)$/;
const ITEM = /^( {0,3})([-*+]|\d{1,9}[.)])(?:([ \t]+)(.*))?$/;
const DELIM = /^ {0,3}\|?[ \t]*:?-+:?[ \t]*(?:\|[ \t]*:?-+:?[ \t]*)*\|?[ \t]*$/;
const SETEXT1 = /^ {0,3}=+[ \t]*$/;
const SETEXT2 = /^ {0,3}-+[ \t]*$/;
const blank = l => !l.trim();
const MAX_DEPTH = 12;

function indentOf(l) {
  let n = 0;
  for (const ch of l) {
    if (ch === " ") n++;
    else if (ch === "\t") n += 4 - (n % 4);
    else break;
  }
  return n;
}

function dedent(l, n) {
  let i = 0;
  let w = 0;
  while (i < l.length && w < n && (l[i] === " " || l[i] === "\t")) {
    w += l[i] === "\t" ? 4 - (w % 4) : 1;
    i++;
  }
  return l.slice(i);
}

function cells(l) {
  let s = l.trim();
  if (s.startsWith("|")) s = s.slice(1);
  if (s.endsWith("|") && !s.endsWith("\\|")) s = s.slice(0, -1);
  const out = [];
  let cur = "";
  let tick = false;
  for (let i = 0; i < s.length; i++) {
    const ch = s[i];
    if (ch === "\\" && s[i + 1] === "|") {
      cur += "|";
      i++;
    } else if (ch === "`") {
      tick = !tick;
      cur += ch;
    } else if (ch === "|" && !tick) {
      out.push(cur.trim());
      cur = "";
    } else cur += ch;
  }
  out.push(cur.trim());
  return out;
}

const tableStart = (lines, i) => lines[i].includes("|") && i + 1 < lines.length && DELIM.test(lines[i + 1]) && lines[i + 1].includes("-") && (lines[i + 1].includes("|") || cells(lines[i]).length > 1);

function interrupts(l, lines, i) {
  if (FENCE.test(l) || HEAD.test(l) || RULE.test(l) || QUOTE.test(l)) return true;
  const m = ITEM.exec(l);
  if (m && m[4] && m[4].trim() && (!/\d/.test(m[2]) || /^1[.)]$/.test(m[2]))) return true;
  return tableStart(lines, i);
}

function list(lines, i, depth) {
  const first = ITEM.exec(lines[i]);
  const ordered = /\d/.test(first[2]);
  const mark = ordered ? first[2].slice(-1) : first[2];
  const start = ordered ? parseInt(first[2], 10) : 1;
  const items = [];
  while (i < lines.length) {
    const m = ITEM.exec(lines[i]);
    if (!m || /\d/.test(m[2]) !== ordered || (ordered ? m[2].slice(-1) : m[2]) !== mark) break;
    const rest = m[4] || "";
    const pad = m[3] ? Math.min(m[3].length, 4) : 1;
    const width = m[1].length + m[2].length + (rest.trim() ? pad : 1);
    const body = [rest];
    i++;
    let gap = false;
    while (i < lines.length) {
      const l = lines[i];
      if (blank(l)) {
        gap = true;
        body.push("");
        i++;
        continue;
      }
      if (indentOf(l) >= width) {
        body.push(dedent(l, width));
        gap = false;
        i++;
        continue;
      }
      if (!gap && !ITEM.test(l) && !interrupts(l, lines, i) && !blank(body[body.length - 1])) {
        body.push(l.trim());
        i++;
        continue;
      }
      break;
    }
    while (body.length && blank(body[body.length - 1])) body.pop();
    let task = null;
    const tm = /^\[([ xX])\][ \t]+/.exec(body[0] || "");
    if (tm) {
      task = tm[1] !== " ";
      body[0] = body[0].slice(tm[0].length);
    }
    items.push({ task, blocks: parseBlocks(body, depth + 1) });
    if (gap && i < lines.length && !ITEM.test(lines[i])) break;
    while (i < lines.length && blank(lines[i])) {
      const next = lines.slice(i).find(l => !blank(l));
      const nm = next && ITEM.exec(next);
      if (!nm || /\d/.test(nm[2]) !== ordered) break;
      i++;
    }
  }
  return [{ t: ordered ? "ol" : "ul", start, items }, i];
}

function parseBlocks(lines, depth = 0) {
  const out = [];
  if (depth > MAX_DEPTH) {
    const text = lines.join("\n").trim();
    if (text) out.push({ t: "p", c: inline(text) });
    return out;
  }
  let i = 0;
  while (i < lines.length) {
    const l = lines[i];
    if (blank(l)) {
      i++;
      continue;
    }
    let m = FENCE.exec(l);
    if (m) {
      const ch = m[1][0];
      const len = m[1].length;
      const ind = indentOf(l);
      const body = [];
      let open = true;
      i++;
      while (i < lines.length) {
        const c = lines[i];
        const t = c.trim();
        if (indentOf(c) < 4 && t.length >= len && [...t].every(x => x === ch)) {
          open = false;
          i++;
          break;
        }
        body.push(dedent(c, ind));
        i++;
      }
      out.push({ t: "code", lang: m[2] || "", text: body.join("\n"), open });
      continue;
    }
    m = HEAD.exec(l);
    if (m) {
      out.push({ t: "h", n: m[1].length, c: inline(m[2] || ""), src: m[2] || "" });
      i++;
      continue;
    }
    if (RULE.test(l)) {
      out.push({ t: "hr" });
      i++;
      continue;
    }
    if (QUOTE.test(l)) {
      const body = [];
      while (i < lines.length && !blank(lines[i])) {
        const q = QUOTE.exec(lines[i]);
        if (q) body.push(q[1]);
        else if (body.length && !interrupts(lines[i], lines, i)) body.push(lines[i]);
        else break;
        i++;
      }
      out.push({ t: "quote", blocks: parseBlocks(body, depth + 1) });
      continue;
    }
    if (ITEM.test(l)) {
      const [b, next] = list(lines, i, depth);
      out.push(b);
      i = next;
      continue;
    }
    if (tableStart(lines, i)) {
      const head = cells(l);
      const align = cells(lines[i + 1]).map(c => (c.startsWith(":") && c.endsWith(":") ? "center" : c.endsWith(":") ? "right" : c.startsWith(":") ? "left" : ""));
      i += 2;
      const rows = [];
      while (i < lines.length && !blank(lines[i]) && lines[i].includes("|")) {
        const r = cells(lines[i]);
        rows.push(head.map((_, k) => inline(r[k] || "")));
        i++;
      }
      out.push({ t: "table", align: head.map((_, k) => align[k] || ""), head: head.map(c => inline(c)), rows });
      continue;
    }
    const para = [l];
    i++;
    let level = 0;
    while (i < lines.length && !blank(lines[i])) {
      if (SETEXT1.test(lines[i])) {
        level = 1;
        i++;
        break;
      }
      if (SETEXT2.test(lines[i]) && lines[i].trim().length > 1) {
        level = 2;
        i++;
        break;
      }
      if (interrupts(lines[i], lines, i)) break;
      para.push(lines[i]);
      i++;
    }
    const text = para.map(x => x.replace(/^[ \t]+/, "")).join("\n");
    out.push(level ? { t: "h", n: level, c: inline(text.replace(/\n/g, " ")), src: text.replace(/\n/g, " ") } : { t: "p", c: inline(text), src: text });
  }
  return out;
}

const PUNCT = /[!"#$%&'()*+,\-./:;<=>?@[\\\]^_`{|}~]/;
const SPACE = /\s/;
const WORD = /[\p{L}\p{N}]/u;
const URL_AT = /^https?:\/\/[^\s<>`"'\])]*[^\s<>`"'\]).,;:!?*_~]/i;
const safeHref = u => (/^https?:\/\/[^\s]+$/i.test(u) ? u : "");

function findClose(s, from, mark) {
  const single = mark.length === 1;
  for (let j = s.indexOf(mark, from); j >= 0; j = s.indexOf(mark, j + 1)) {
    if (j <= from - 1) continue;
    if (s[j - 1] === "\\" || SPACE.test(s[j - 1] || " ")) continue;
    let k = j;
    while (s[k + mark.length] === mark[0]) k++;
    if (single && k !== j && mark[0] === "*") {
      if ((k - j) % 2 === 0) k = j;
    }
    if (mark[0] === "_" && WORD.test(s[k + mark.length] || "")) continue;
    if (k + mark.length > s.length) continue;
    if (k - from < 1) continue;
    return k;
  }
  return -1;
}

function linkAt(s, i) {
  let d = 0;
  let j = i;
  for (; j < s.length; j++) {
    if (s[j] === "\\") {
      j++;
      continue;
    }
    if (s[j] === "[") d++;
    else if (s[j] === "]" && --d === 0) break;
  }
  if (j >= s.length || s[j + 1] !== "(") return null;
  let p = 0;
  let k = j + 2;
  for (; k < s.length; k++) {
    if (s[k] === "(") p++;
    else if (s[k] === ")") {
      if (p === 0) break;
      p--;
    } else if (s[k] === "\n") return null;
  }
  if (k >= s.length) return null;
  const dest = s.slice(j + 2, k).trim().replace(/^<(.*)>$/, "$1").replace(/\s+(".*"|'.*')$/, "");
  return { label: s.slice(i + 1, j), href: dest, end: k + 1 };
}

export function inline(s, live = false, depth = 0) {
  const out = [];
  let buf = "";
  const flush = () => {
    if (buf) out.push({ t: "text", v: buf });
    buf = "";
  };
  const push = n => {
    flush();
    out.push(n);
  };
  if (depth > MAX_DEPTH) return [{ t: "text", v: s }];
  let i = 0;
  while (i < s.length) {
    const ch = s[i];
    if (ch === "\\" && i + 1 < s.length && PUNCT.test(s[i + 1])) {
      buf += s[i + 1];
      i += 2;
      continue;
    }
    if (ch === "\\" && s[i + 1] === "\n") {
      push({ t: "br" });
      i += 2;
      continue;
    }
    if (ch === "\n") {
      buf = buf.replace(/ +$/, "");
      push({ t: "br" });
      i++;
      continue;
    }
    if (ch === "`") {
      let n = 1;
      while (s[i + n] === "`") n++;
      const fence = "`".repeat(n);
      let j = s.indexOf(fence, i + n);
      while (j >= 0 && s[j + n] === "`") {
        let e = j;
        while (s[e] === "`") e++;
        j = s.indexOf(fence, e);
      }
      if (j >= 0) {
        let v = s.slice(i + n, j).replace(/\n/g, " ");
        if (/^ .*[^ ].* $/.test(v)) v = v.slice(1, -1);
        push({ t: "code", v });
        i = j + n;
        continue;
      }
      if (live) {
        push({ t: "code", v: s.slice(i + n) });
        break;
      }
      buf += fence;
      i += n;
      continue;
    }
    if ((ch === "*" || ch === "_" || ch === "~") && !(ch === "_" && WORD.test(s[i - 1] || ""))) {
      const dbl = s[i + 1] === ch;
      if (ch === "~" && !dbl) {
        buf += ch;
        i++;
        continue;
      }
      const mark = dbl ? ch + ch : ch;
      const after = s[i + mark.length];
      if (after && !SPACE.test(after) && !(dbl && after === ch && ch === "~")) {
        const j = findClose(s, i + mark.length, mark);
        const t = ch === "~" ? "s" : dbl ? "b" : "i";
        if (j >= 0) {
          push({ t, c: inline(s.slice(i + mark.length, j), live, depth + 1) });
          i = j + mark.length;
          continue;
        }
        if (live && !s.slice(i + mark.length).includes("\n")) {
          push({ t, c: inline(s.slice(i + mark.length), live, depth + 1) });
          break;
        }
      }
      let n = 1;
      while (s[i + n] === ch) n++;
      buf += s.slice(i, i + n);
      i += n;
      continue;
    }
    if (ch === "[" || (ch === "!" && s[i + 1] === "[")) {
      const at = ch === "!" ? i + 1 : i;
      const l = linkAt(s, at);
      if (l) {
        const href = safeHref(l.href);
        const c = inline(l.label, live, depth + 1);
        if (href) push({ t: "a", href, c: c.length ? c : [{ t: "text", v: href }] });
        else {
          flush();
          out.push(...c);
        }
        i = l.end;
        continue;
      }
      buf += ch;
      i++;
      continue;
    }
    if (ch === "<") {
      const m = /^<(https?:\/\/[^\s<>]+)>/i.exec(s.slice(i));
      if (m) {
        push({ t: "a", href: m[1], c: [{ t: "text", v: m[1] }] });
        i += m[0].length;
        continue;
      }
    }
    if ((ch === "h" || ch === "H") && !WORD.test(s[i - 1] || "")) {
      const m = URL_AT.exec(s.slice(i));
      if (m) {
        push({ t: "a", href: m[0], c: [{ t: "text", v: m[0] }] });
        i += m[0].length;
        continue;
      }
    }
    if (ch === " " && s[i + 1] === " ") {
      let n = 0;
      while (s[i + n] === " ") n++;
      if (s[i + n] === "\n") {
        push({ t: "br" });
        i += n + 1;
        continue;
      }
    }
    buf += ch;
    i++;
  }
  flush();
  return out;
}

export function parse(text, live = false) {
  const lines = String(text || "").replace(/\r\n?/g, "\n").replace(/\n+$/, "").split("\n");
  const blocks = parseBlocks(lines);
  const last = live && blocks.length ? deepest(blocks[blocks.length - 1]) : null;
  if (last) last.c = inline(last.src, true);
  return blocks;
}

function deepest(b) {
  if (b.t === "p" || b.t === "h") return b;
  if (b.t === "quote") return b.blocks.length ? deepest(b.blocks[b.blocks.length - 1]) : null;
  if ((b.t === "ul" || b.t === "ol") && b.items.length) {
    const it = b.items[b.items.length - 1];
    return it.blocks.length ? deepest(it.blocks[it.blocks.length - 1]) : null;
  }
  return null;
}
