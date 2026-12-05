const COMMON = { "。": ".", "“": '"', "”": '"', "‘": "'", "’": "'", "《": "<", "》": ">", "【": "[", "】": "]", "……": "^", "——": "_", "·": "`", "…": "...", "￥": "$", "、": "\\" };
const JA = { "￥": "\\", "¥": "\\", "、": ",", "。": "." };
const PATTERN = {
  zh: /……|——|[！-～　。“”‘’《》【】·…￥、]/g,
  ja: /[！-～　￥¥、。]/g,
  other: /[！-～　]/g,
};

const one = (c, table) => (c === "　" ? " " : table && table[c] !== undefined ? table[c] : c.length === 1 && c >= "！" && c <= "～" ? String.fromCharCode(c.charCodeAt(0) - 0xfee0) : c);

export function narrow(s, lang = "") {
  const key = lang === "zh" || lang === "ja" ? lang : "other";
  const table = key === "zh" ? COMMON : key === "ja" ? JA : null;
  return s.replace(PATTERN[key], c => one(c, table));
}

export function narrowTyped(s, lang, quote = "", st = { wide: false }) {
  let out = "";
  let q = quote;
  let esc = false;
  const chars = Array.from(s);
  for (let i = 0; i < chars.length; i++) {
    let c = chars[i];
    if (q) {
      const n = esc ? c : narrow(c, lang);
      if (esc) esc = false;
      else if (n === q && (n === c || st.wide)) {
        out += n;
        q = "";
        st.wide = false;
        continue;
      } else if (c === "\\" && q === '"') esc = true;
      out += c;
      continue;
    }
    if (lang === "zh" && (c === "…" || c === "—") && chars[i + 1] === c) {
      c += chars[++i];
    }
    let n = narrow(c, lang);
    if (st.unknown && n !== c && (n === "'" || n === '"')) n = c;
    out += n;
    if (esc) esc = false;
    else if (n === "\\") esc = true;
    else if (n === "'" || n === '"') {
      q = n;
      st.wide = n !== c;
    }
  }
  return out;
}

const PROMPT = /[$#%>❯»λ➜] ?$/;

export const looksLikePrompt = before => PROMPT.test(before) && before.trim() !== ">";

export class Line {
  constructor() {
    this.text = null;
    this.wait = true;
    this.ahead = false;
    this.done = null;
    this.after = false;
  }

  reset() {
    this.text = null;
    this.wait = true;
    this.ahead = false;
    this.done = null;
    this.after = false;
  }

  lost() {
    this.text = null;
    this.wait = false;
    this.after = false;
  }

  enter() {
    this.done = this.text;
    this.text = null;
    this.wait = true;
    this.ahead = false;
    this.after = false;
  }

  prompt() {
    if (!this.wait || this.ahead) return false;
    this.text = "";
    this.wait = false;
    this.after = this.done != null && this.done !== "";
    return true;
  }

  input(d) {
    if (d.startsWith("\x1b[200~")) {
      const body = d.slice(6).replace(/\x1b\[201~$/, "");
      if (/[\r\n\x1b]/.test(body)) return this.lost();
      for (const c of body) this.char(c);
      return;
    }
    if (d.length > 1 && /[\r\n]/.test(d)) return this.lost();
    if (d.includes("\x1b")) {
      if (this.wait) this.ahead = true;
      return this.lost();
    }
    for (const c of d) this.char(c);
  }

  char(c) {
    if (c === "\r") return this.enter();
    if (c === "\x03") {
      this.enter();
      this.done = null;
      return;
    }
    this.after = false;
    if (this.wait) {
      this.ahead = true;
      return;
    }
    if (this.text === null) return;
    if (c === "\x15") this.text = "";
    else if (c === "\x7f" || c === "\b") this.text = Array.from(this.text).slice(0, -1).join("");
    else if (c === "\x17") this.text = this.text.replace(/\S*\s*$/, "");
    else if (c === "\x0c") return;
    else if (c < " ") this.lost();
    else this.text += c;
  }
}
