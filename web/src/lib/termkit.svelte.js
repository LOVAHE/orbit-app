import { app, prefs } from "./store.svelte.js";
import { saveQuietly } from "./crypto.js";
import { termSettings } from "./termthemes.js";

export const kit = $state({ ctl: null, page: "keys" });

const saved = () => app.vault.prefs || {};

export const termPrefs = () => termSettings(saved().term);

export function setTerm(patch) {
  const p = prefs();
  p.term = Object.assign({}, termSettings(p.term), patch);
  saveQuietly();
}

export function snippetsFor(serverId) {
  const all = saved().snippets;
  return (Array.isArray(all) ? all : []).filter(s => s && typeof s.text === "string" && (!s.server || s.server === serverId));
}

export function saveSnippet(snip) {
  const p = prefs();
  const all = Array.isArray(p.snippets) ? p.snippets.filter(s => s && s.id !== snip.id) : [];
  const at = Array.isArray(p.snippets) ? p.snippets.findIndex(s => s && s.id === snip.id) : -1;
  all.splice(at < 0 ? all.length : at, 0, snip);
  p.snippets = all;
  saveQuietly();
}

export function dropSnippet(id) {
  const p = prefs();
  p.snippets = (Array.isArray(p.snippets) ? p.snippets : []).filter(s => s && s.id !== id);
  saveQuietly();
}
