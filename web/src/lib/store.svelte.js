export const app = $state({
  me: null,
  unlocked: false,
  vault: { servers: [], prefs: {} },
  live: {},
  view: { name: "list", id: null, range: 0 },
  sheet: null,
  alertLog: [],
  flipped: {},
  open: {},
  focus: null,
  tab: "overview",
  selected: null,
  query: "",
});

export const data = new Map();
export const keys = { vault: null, cache: null, userId: null, boxKey: null, boxPq: null, gen: 0 };
function tabId() {
  let id = null;
  try {
    id = sessionStorage.getItem("orbit.tab");
  } catch (e) {}
  if (!/^[0-9a-f]{18}$/.test(id || "")) {
    id = Array.from(crypto.getRandomValues(new Uint8Array(9)), b => b.toString(16).padStart(2, "0")).join("");
    try {
      sessionStorage.setItem("orbit.tab", id);
    } catch (e) {}
  }
  return id;
}

export const TAB = tabId();

export function entry(id) {
  if (!data.has(id)) data.set(id, { snap: null, cpu: [], mem: [], dsk: [], rx: [], rxRaw: [], cores: [], hist: [], gen: 0, tries: 0 });
  return data.get(id);
}

export function liveOf(id) {
  if (!app.live[id]) app.live[id] = { state: "connecting", error: null, latency: null, hop: null, at: 0, tick: 0 };
  return app.live[id];
}

export const prefs = () => app.vault.prefs || (app.vault.prefs = {});
export const serverById = id => app.vault.servers.find(s => s.id === id) || null;
