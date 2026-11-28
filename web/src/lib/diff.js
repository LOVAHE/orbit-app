const DIFF_CELLS = 9000000;

const linesOf = text => {
  if (!text) return [];
  const out = text.split("\n");
  if (out[out.length - 1] === "") out.pop();
  return out;
};

export function diffLines(before, after) {
  const a = linesOf(before);
  const b = linesOf(after);
  let head = 0;
  while (head < a.length && head < b.length && a[head] === b[head]) head++;
  let tail = 0;
  while (tail < a.length - head && tail < b.length - head && a[a.length - 1 - tail] === b[b.length - 1 - tail]) tail++;
  const x = a.slice(head, a.length - tail);
  const y = b.slice(head, b.length - tail);
  const out = [];
  for (let i = 0; i < head; i++) out.push({ k: " ", t: a[i], a: i + 1, b: i + 1 });
  const n = x.length;
  const m = y.length;
  if (n && m && (n + 1) * (m + 1) <= DIFF_CELLS) {
    const w = m + 1;
    const L = new Uint16Array((n + 1) * w);
    for (let i = n - 1; i >= 0; i--) for (let j = m - 1; j >= 0; j--) L[i * w + j] = x[i] === y[j] ? L[(i + 1) * w + j + 1] + 1 : Math.max(L[(i + 1) * w + j], L[i * w + j + 1]);
    let i = 0;
    let j = 0;
    while (i < n || j < m) {
      if (i < n && j < m && x[i] === y[j]) {
        out.push({ k: " ", t: x[i], a: head + i + 1, b: head + j + 1 });
        i++;
        j++;
      } else if (i < n && (j === m || L[(i + 1) * w + j] >= L[i * w + j + 1])) {
        out.push({ k: "-", t: x[i], a: head + i + 1, b: 0 });
        i++;
      } else {
        out.push({ k: "+", t: y[j], a: 0, b: head + j + 1 });
        j++;
      }
    }
  } else {
    for (let i = 0; i < n; i++) out.push({ k: "-", t: x[i], a: head + i + 1, b: 0 });
    for (let j = 0; j < m; j++) out.push({ k: "+", t: y[j], a: 0, b: head + j + 1 });
  }
  for (let i = 0; i < tail; i++) out.push({ k: " ", t: a[a.length - tail + i], a: a.length - tail + i + 1, b: b.length - tail + i + 1 });
  return out;
}

export function hunks(lines, context = 3) {
  const keep = new Uint8Array(lines.length);
  lines.forEach((l, i) => {
    if (l.k === " ") return;
    for (let j = Math.max(0, i - context); j <= Math.min(lines.length - 1, i + context); j++) keep[j] = 1;
  });
  const out = [];
  let skipped = 0;
  lines.forEach((l, i) => {
    if (keep[i]) {
      if (skipped) out.push({ k: "…", n: skipped });
      skipped = 0;
      out.push(l);
    } else skipped++;
  });
  if (skipped && out.length) out.push({ k: "…", n: skipped });
  return out;
}
