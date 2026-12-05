import { keys } from "../lib/store.svelte.js";
import { api } from "../lib/util.js";
import { deriveKey } from "../lib/crypto.js";
import { themeAtBoot, unlocked } from "../lib/session.js";

const failed = text => window.__boot && window.__boot.fault && window.__boot.fault(text);

export async function start() {
  themeAtBoot();
  let m = null;
  try {
    m = (window.__boot && (await window.__boot.me)) || (await api("/me"));
  } catch (e) {}
  if (!m || !m.local || !m.seed || !m.userId) return failed("/api/me");
  performance.mark("orbit:me");
  try {
    const seed = Uint8Array.from(atob(m.seed), c => c.charCodeAt(0));
    Object.assign(keys, { userId: m.userId, boxKey: m.boxKey, boxPq: m.boxPq, vault: await deriveKey(seed, m.userId), cache: await deriveKey(seed, m.userId, "orbit-cache") });
    performance.mark("orbit:keys");
    await unlocked({ local: true, registered: true, signedIn: true, version: m.version || "", platform: m.platform || "" }, m.vault);
  } catch (e) {
    keys.vault = keys.cache = null;
    failed((e && e.name ? e.name + ": " : "") + ((e && e.message) || "vault"));
  }
}
