import { api } from "./util.js";

const KEEP = 30000;
const SHOW = 8;
const seen = new Map();
const homes = new Map();

const isDir = e => e.kind === "d" || (e.kind === "l" && e.target === "d");

async function names(server, parent) {
  const key = server.id + "\n" + parent;
  const hit = seen.get(key);
  if (hit && Date.now() - hit.at < KEEP) return hit.names;
  let ask = parent === "/" ? "/" : parent.replace(/\/+$/, "");
  if (ask === "~") ask = "";
  else if (ask.startsWith("~/")) {
    if (!homes.has(server.id)) homes.set(server.id, (await api("/files/list", { id: server.id, path: "" })).path);
    ask = homes.get(server.id) + ask.slice(1);
  }
  const r = await api("/files/list", { id: server.id, path: ask });
  if (ask === "") homes.set(server.id, r.path);
  const list = r.entries
    .filter(isDir)
    .map(e => e.name)
    .sort((a, b) => a.localeCompare(b));
  seen.set(key, { at: Date.now(), names: list });
  return list;
}

export async function dirHints(server, typed) {
  if (!(typed.startsWith("/") || typed.startsWith("~/"))) return [];
  const cut = typed.lastIndexOf("/");
  const parent = typed.slice(0, cut + 1);
  const stem = typed.slice(cut + 1);
  const low = stem.toLowerCase();
  let list;
  try {
    list = await names(server, parent);
  } catch (e) {
    return [];
  }
  return list
    .filter(n => n.toLowerCase().startsWith(low) && (stem.startsWith(".") || !n.startsWith(".")))
    .slice(0, SHOW)
    .map(n => ({ name: n, path: parent + n }));
}

export const tidyDir = d => {
  const v = d.trim();
  return v.length > 1 ? v.replace(/\/+$/, "") || "/" : v;
};
