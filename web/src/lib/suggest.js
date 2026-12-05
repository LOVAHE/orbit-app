import { libraryFor } from "./cmdlib.js";

export const K = 0.1;
export const ALPHA = 0.4;
export const HALF = 200;
export const FLOOR = 0.25;
export const LIB_W = 0.5;
export const EXT = 0.6;
export const BEAM = 8;
export const DEPTH = 4;
export const TOP = 6;
export const SCAN = 48;

const BOS = 0;
const EOS = 1;
const SHIFT = 2 ** 21;

export function words(s) {
  const out = [];
  let cur = "";
  let q = "";
  let has = false;
  for (let i = 0; i < s.length; i++) {
    const c = s[i];
    if (q) {
      cur += c;
      if (c === q) q = "";
      else if (c === "\\" && q === '"' && i + 1 < s.length) cur += s[++i];
      continue;
    }
    if (c === "'" || c === '"') {
      q = c;
      cur += c;
      has = true;
    } else if (c === "\\" && i + 1 < s.length) {
      cur += c + s[++i];
      has = true;
    } else if (c === " " || c === "\t" || c === "\n") {
      if (has) out.push(cur);
      cur = "";
      has = false;
    } else {
      cur += c;
      has = true;
    }
  }
  if (has) out.push(cur);
  return { tokens: out, trailing: !has, open: !!q, quote: q };
}

const FLAGS = new Set(["-p", "--password", "--passwd", "--pass", "--token", "--secret", "--api-key", "--apikey", "--auth-token", "--access-token", "--client-secret", "--private-key", "-passin", "-passout", "-pass"]);
const MYSQL = new Set(["mysql", "mariadb", "mysqldump", "mysqladmin", "mariadb-dump", "mysqlimport", "mysqlshow", "mysqlcheck", "sshpass"]);
const USERFLAG = new Set(["-u", "--user", "--proxy-user", "-U", "--http-user"]);
const ARGFLAG = { "redis-cli": new Set(["-a", "--pass", "--askpass"]), "smbclient": new Set(["-U", "--user"]), "sshpass": new Set(["-p"]) };
const ASSIGN = /(pass(word|wd)?|pwd|token|secret|key|auth|creds?|credentials?)=/i;
const HEADER = /(authorization|api-?key|auth-token|private-token|cookie)\s*:|\b(bearer|basic)\s/i;
const USERINFO = /:\/\/[^/\s:@]+:[^/\s@]+@/;
const PREFIX = /^(ghp_|gho_|ghs_|ghu_|github_pat_|glpat-|sk-|sk_live_|rk_live_|xox[abprs]-|AKIA|ASIA|AIza|eyJ)/;
const OPAQUE = /^[A-Za-z0-9+/_.~=-]+$/;
export const PRINTABLE = /[\p{C}\p{Zl}\p{Zp}]/gu;

export const printable = s => s.replace(/\t/g, " ").replace(PRINTABLE, "");

function entropy(s) {
  const n = {};
  for (const c of s) n[c] = (n[c] || 0) + 1;
  let h = 0;
  for (const k in n) {
    const p = n[k] / s.length;
    h -= p * Math.log2(p);
  }
  return h;
}

function opaque(seg) {
  if (seg.length < 20 || !OPAQUE.test(seg)) return false;
  if (/^[0-9a-f]{32,}$/i.test(seg)) return true;
  let digits = 0;
  let upper = 0;
  for (const c of seg) {
    if (c >= "0" && c <= "9") digits++;
    else if (c >= "A" && c <= "Z") upper++;
  }
  return digits > 0 && (digits + upper) / seg.length >= 0.25 && entropy(seg) >= 3.8;
}

export function randomish(tok) {
  if (tok.length < 20) return false;
  const core = tok.replace(/^['"]+|['"]+$/g, "");
  if (!(core.includes("/") && core.includes(".")) && opaque(core)) return true;
  for (const seg of core.split(/[:@=,;]/)) if (!(seg.includes("/") && seg.includes(".")) && opaque(seg)) return true;
  for (const seg of core.split(/[/:@=,;]/)) if (seg.length >= 20 && (PREFIX.test(seg) || /^[0-9a-f]{32,}$/i.test(seg))) return true;
  for (const seg of core.split(/[/:@=,;?&#]/)) if (seg.length >= 20 && !seg.includes(".") && opaque(seg)) return true;
  return false;
}

const base = tk => tk.replace(/^['"]+|['"]+$/g, "").replace(/^.*\//, "");

export function secretToken(tok, progs) {
  const t = tok.replace(/^['"]+|['"]+$/g, "");
  if (ASSIGN.test(t) || HEADER.test(t) || USERINFO.test(t)) return true;
  if (/^--[\w-]*(password|passwd|pass|token|secret|api-?key|credential)[\w-]*=/i.test(t)) return true;
  if (/^(pass|env|file):\S/.test(t)) return true;
  if (t.length > 2 && t[0] === "-" && t[1] === "p") for (const p of MYSQL) if (progs.has(p)) return true;
  if (/^(-u\S*:|--(proxy-)?user=\S*:|-U\S*%)/.test(t)) return true;
  return randomish(t);
}

export function cleanTokens(tokens) {
  const progs = new Set();
  const keep = [];
  let prev = "";
  for (const tk of tokens) {
    const t = tk.replace(/^['"]+|['"]+$/g, "");
    if (secretToken(tk, progs)) break;
    if (USERFLAG.has(prev) && /[:%]/.test(t)) break;
    keep.push(tk);
    if (FLAGS.has(t)) break;
    if (t[0] === "-" && progs.size) {
      let stop = false;
      for (const p in ARGFLAG) if (progs.has(p) && ARGFLAG[p].has(t)) stop = true;
      if (stop) break;
    }
    progs.add(base(tk));
    prev = t;
  }
  return keep;
}

export const clean = line => cleanTokens(words(line).tokens);

export const recency = age => FLOOR + (1 - FLOOR) * Math.pow(0.5, age / HALF);

export function build(history, tools) {
  const ids = new Map([["<s>", BOS], ["</s>", EOS]]);
  const names = ["<s>", "</s>"];
  const id = w => {
    let i = ids.get(w);
    if (i === undefined) {
      i = names.length;
      ids.set(w, i);
      names.push(w);
    }
    return i;
  };
  const uni = [0, 0];
  const hist = [0, 0];
  const next1 = new Map();
  const next2 = new Map();
  const tot1 = new Map();
  const tot2 = new Map();
  let total = 0;
  const bump = (map, key, w, by) => {
    let m = map.get(key);
    if (!m) map.set(key, (m = new Map()));
    m.set(w, (m.get(w) || 0) + by);
  };
  const add = (seq, by) => {
    let u = BOS;
    let v = BOS;
    for (let i = 0; i <= seq.length; i++) {
      const w = i < seq.length ? seq[i] : EOS;
      const ctx = u * SHIFT + v;
      bump(next2, ctx, w, by);
      tot2.set(ctx, (tot2.get(ctx) || 0) + by);
      bump(next1, v, w, by);
      tot1.set(v, (tot1.get(v) || 0) + by);
      uni[w] = (uni[w] || 0) + by;
      total += by;
      u = v;
      v = w;
    }
  };
  const lines = new Map();
  const order = [];
  const cmdNext = new Map();
  const progNext = new Map();
  let prev = null;
  const memo = new Map();
  const n = history.length;
  for (let i = 0; i < n; i++) {
    const raw = typeof history[i] === "string" && !history[i].includes("\n") ? printable(history[i]).trim() : "";
    if (!raw) {
      prev = null;
      continue;
    }
    let toks = memo.get(raw);
    if (!toks) memo.set(raw, (toks = clean(raw)));
    if (!toks.length) {
      prev = null;
      continue;
    }
    const seq = toks.map(id);
    add(seq, 1);
    for (const w of seq) hist[w] = (hist[w] || 0) + 1;
    const text = toks.join(" ");
    let e = lines.get(text);
    if (!e) {
      e = { text, toks, seq, last: i, n: 0 };
      lines.set(text, e);
      order.push(e);
    }
    e.last = i;
    e.n++;
    if (prev) {
      bump(cmdNext, prev.text, text, 1);
      bump(progNext, prev.toks[0], text, 1);
    }
    prev = e;
  }
  const lib = [];
  for (const { c, w } of libraryFor(tools)) {
    const toks = words(c).tokens;
    const seq = toks.map(id);
    add(seq, LIB_W * w);
    lib.push({ text: toks.join(" "), toks, seq, w });
  }
  for (let i = 0; i < uni.length; i++) if (uni[i] === undefined) uni[i] = 0;
  const libText = new Map(lib.map(e => [e.text, e]));
  const m = { fol: new Map(), libText, ids, names, uni, hist, next1, next2, tot1, tot2, total, lines, order, lib, cmdNext, progNext, size: n };
  for (const e of order) {
    e.rec = recency(n - 1 - e.last);
    e.sc = [score(m, [], e.seq)];
    if (e.seq.length > 1) e.sc[1] = score(m, e.seq.slice(0, 1), e.seq.slice(1));
  }
  const heads = new Set(order.map(e => e.seq[0]));
  for (const w of heads) ranked(m, BOS, w);
  order.sort((a, b) => b.n * b.rec - a.n * a.rec);
  for (const e of lib) e.sc = [score(m, [], e.seq)];
  ranked(m, BOS, BOS);
  return m;
}

function prob(m, u, v, w) {
  const V = m.names.length;
  if (u >= 0 && v >= 0) {
    const ctx = u * SHIFT + v;
    const f = m.next2.get(ctx);
    const c = f && f.get(w);
    if (c) return (c + K) / (m.tot2.get(ctx) + K * V);
  }
  let p2;
  if (v >= 0) {
    const f = m.next1.get(v);
    const c = f && f.get(w);
    if (c) p2 = (c + K) / (m.tot1.get(v) + K * V);
  }
  if (p2 === undefined) p2 = ALPHA * (((w >= 0 ? m.uni[w] : 0) + K) / (m.total + K * V));
  return ALPHA * p2;
}

export function split(line) {
  const { tokens, trailing } = words(line);
  return trailing ? { ctx: tokens, part: "" } : { ctx: tokens.slice(0, -1), part: tokens[tokens.length - 1] };
}

const lookup = (m, w) => {
  const i = m.ids.get(w);
  return i === undefined ? -1 : i;
};

const start = seq => ({ u: seq.length >= 2 ? seq[seq.length - 2] : BOS, v: seq.length ? seq[seq.length - 1] : BOS });

function score(m, ctxSeq, rest) {
  let { u, v } = start(ctxSeq);
  let p = 1;
  for (const w of rest) {
    p *= prob(m, u, v, w);
    u = v;
    v = w;
  }
  return p * prob(m, u, v, EOS);
}

function fits(toks, ctx, part) {
  if (toks.length <= ctx.length) return false;
  for (let i = 0; i < ctx.length; i++) if (toks[i] !== ctx[i]) return false;
  const nxt = toks[ctx.length];
  if (!nxt.startsWith(part)) return false;
  return !(toks.length === ctx.length + 1 && nxt === part);
}

function ranked(m, u, v) {
  const key = u + "," + v;
  let list = m.fol.get(key);
  if (list) return list;
  const seen = new Set();
  const f2 = u >= 0 && v >= 0 ? m.next2.get(u * SHIFT + v) : null;
  if (f2) for (const w of f2.keys()) seen.add(w);
  const f1 = v >= 0 ? m.next1.get(v) : null;
  if (f1) for (const w of f1.keys()) seen.add(w);
  const flag = v >= 0 && m.names[v].startsWith("-");
  list = [];
  for (const w of seen) if (!flag || (f2 && f2.has(w))) list.push([w, prob(m, u, v, w)]);
  list.sort((a, b) => b[1] - a[1]);
  m.fol.set(key, list);
  return list;
}

function followers(m, u, v, part, first) {
  const list = ranked(m, u, v);
  if (!first) return list.slice(0, BEAM);
  const out = [];
  for (const it of list) {
    if (it[0] === EOS || !m.names[it[0]].startsWith(part) || m.names[it[0]] === part) continue;
    out.push(it);
    if (out.length === BEAM) break;
  }
  if (part && !out.length) {
    const any = m.order.length > 0;
    for (let w = 2; w < m.names.length; w++) if ((!any || m.hist[w] > 0) && m.names[w].startsWith(part) && m.names[w] !== part) out.push([w, prob(m, u, v, w), true]);
    out.sort((a, b) => b[1] - a[1]);
    out.length = Math.min(out.length, BEAM);
  }
  return out;
}

const scored = (m, e, ctxSeq) => {
  const k = ctxSeq.length;
  if (!e.sc) e.sc = [];
  if (e.sc[k] === undefined) e.sc[k] = score(m, ctxSeq, e.seq.slice(k));
  return e.sc[k];
};

export function rank(m, line) {
  if (!m) return [];
  const { ctx, part } = split(line);
  if (!ctx.length && !part) return [];
  const ctxSeq = ctx.map(w => lookup(m, w));
  const head = ctx.join(" ");
  const pre = ctx.length ? head + " " + part : part;
  const found = new Map();
  const put = (text, s, src) => {
    const had = found.get(text);
    if (!had || had.s < s) found.set(text, { text, s, src: had && had.src === "history" ? "history" : src });
    else if (src === "history") had.src = "history";
  };
  let hits = 0;
  for (const e of m.order) {
    if (!e.text.startsWith(pre) || !fits(e.toks, ctx, part)) continue;
    put(e.text, scored(m, e, ctxSeq) * e.rec, "history");
    if (++hits === SCAN) break;
  }
  for (const e of m.lib) {
    if (!e.text.startsWith(pre) || !fits(e.toks, ctx, part)) continue;
    const h = m.lines.get(e.text);
    put(e.text, scored(m, e, ctxSeq) * (h ? h.rec : FLOOR * e.w), h ? "history" : "library");
  }
  let beam = [{ toks: [], p: 1, ...start(ctxSeq) }];
  const ext = m.order.length ? "history" : "library";
  const emit = (toks, p) => {
    const text = ctx.concat(toks.map(w => m.names[w])).join(" ");
    if (text.length <= line.trimEnd().length && text === line.trim()) return;
    const h = m.lines.get(text);
    const l = h ? null : m.libText.get(text);
    put(text, p * (h ? h.rec : l ? FLOOR * l.w : FLOOR * EXT), h ? "history" : l ? "library" : ext);
  };
  for (let d = 0; d < DEPTH && beam.length; d++) {
    const nextBeam = [];
    for (const it of beam) {
      if (it.stop) {
        emit(it.toks, it.p);
        continue;
      }
      for (const [w, p, stop] of followers(m, it.u, it.v, part, d === 0)) {
        const q = it.p * p;
        if (w === EOS) {
          if (it.toks.length) emit(it.toks, q);
        } else nextBeam.push({ toks: it.toks.concat(w), p: q, u: it.v, v: w, stop });
      }
      if (d === 0 && part && it.toks.length === 0) {
        const w = lookup(m, part);
        if (w > 1) {
          const q = it.p * prob(m, it.u, it.v, w);
          nextBeam.push({ toks: [w], p: q, u: it.v, v: w });
        }
      }
    }
    nextBeam.sort((a, b) => b.p - a.p);
    beam = nextBeam.slice(0, BEAM);
    if (d === DEPTH - 1) for (const it of beam) emit(it.toks, it.p);
    else if (beam.length && beam.every(it => it.stop)) {
      for (const it of beam) emit(it.toks, it.p);
      break;
    }
  }
  return [...found.values()].filter(c => c.s > 0 && c.text.startsWith(pre) && c.text !== line.trim()).sort((a, b) => b.s - a.s).slice(0, TOP);
}

export function nextAfter(m, done) {
  if (!m || !m.order.length || !done) return [];
  const toks = clean(done);
  if (!toks.length) return [];
  const text = toks.join(" ");
  const f = m.cmdNext.get(text) || m.progNext.get(toks[0]);
  if (!f) return [];
  let tot = 0;
  for (const c of f.values()) tot += c;
  const out = [];
  for (const [t, c] of f) {
    const e = m.lines.get(t);
    out.push({ text: t, s: ((c + K) / (tot + K * f.size)) * e.rec, src: "history" });
  }
  return out.sort((a, b) => b.s - a.s).slice(0, TOP);
}
