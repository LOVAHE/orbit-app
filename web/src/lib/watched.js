import { app } from "./store.svelte.js";
import { api } from "./util.js";

const WATCHED = ["proc", "port", "pod", "work", "node"];

export function watchedOf(s) {
  const all = s.alert || {};
  return Object.entries(all.items || {})
    .filter(([k, r]) => {
      const i = k.indexOf(":");
      const kind = k.slice(0, i);
      return i > 0 && k.length > i + 1 && WATCHED.includes(kind) && r && r.on === true;
    })
    .map(([k]) => k)
    .sort();
}

export const watchedLabel = (kind, item) => {
  const parts = item.split("/");
  if (kind === "port" && parts.length === 2) return `${parts[1]}/${parts[0]}`;
  if (kind === "work" && parts.length >= 3) return `${parts[0]}/${parts.slice(2).join("/")}`;
  return item;
};

export function relook(s) {
  const L = app.live[s.id];
  if (!L || L.state !== "live") return;
  api("/watching", { id: s.id, watch: watchedOf(s) }).catch(() => {});
}
