export const geo = $state({ ready: false });

let pending = null;

export function loadGeo() {
  if (!pending) {
    pending = import("../geo/index.js").then(() => {
      performance.mark("orbit:geo");
      geo.ready = true;
    });
    pending.catch(() => (pending = null));
  }
  return pending;
}
