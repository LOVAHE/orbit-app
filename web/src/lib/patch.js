const isObj = v => v !== null && typeof v === "object" && !Array.isArray(v);

function merge(old, p) {
  if (!isObj(p)) return p;
  if (Array.isArray(old)) {
    const out = old.slice();
    for (const k in p) out[k] = merge(old[k], p[k]);
    return out;
  }
  if (!isObj(old)) return p;
  const out = { ...old };
  for (const k in p) out[k] = k in old ? merge(old[k], p[k]) : p[k];
  return out;
}

function drop(v, path, i) {
  if (v === null || typeof v !== "object" || !(path[i] in v)) return v;
  const k = path[i];
  const out = Array.isArray(v) ? v.slice() : { ...v };
  if (i < path.length - 1) out[k] = drop(v[k], path, i + 1);
  else if (Array.isArray(out)) out[k] = null;
  else delete out[k];
  return out;
}

export function applyPatch(snap, patch, gone) {
  let base = snap;
  for (const path of gone || []) if (path.length) base = drop(base, path, 0);
  return merge(base, patch);
}
