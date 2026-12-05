const hasErase = b => {
  for (let i = 0; i + 2 < b.length; i++) {
    if (b[i] !== 0x1b || b[i + 1] !== 0x5b) continue;
    let j = i + 2;
    if (b[j] >= 0x30 && b[j] <= 0x33) j++;
    if (b[j] === 0x4a) return true;
  }
  return false;
};

export function holder(write, quiet = 12, most = 60, now = () => performance.now()) {
  let parts = [];
  let timer = 0;
  let start = 0;
  const flush = () => {
    clearTimeout(timer);
    timer = 0;
    if (!parts.length) return;
    const all = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const p of parts) {
      all.set(p, at);
      at += p.length;
    }
    parts = [];
    write(all);
  };
  const push = bytes => {
    if (!parts.length && !hasErase(bytes)) return write(bytes);
    if (!parts.length) start = now();
    parts.push(bytes);
    clearTimeout(timer);
    const left = most - (now() - start);
    if (left <= 0) return flush();
    timer = setTimeout(flush, Math.min(quiet, left));
  };
  return { push, flush, hasErase };
}
