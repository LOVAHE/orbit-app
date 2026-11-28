(() => {
  const post = (message) => window.webkit.messageHandlers.orbit.postMessage(message);
  const shell = Object.freeze({
    save(id, name) {
      post({ op: "save", id: String(id), name: String(name) });
    },
    copy(text) {
      post({ op: "copy", text: String(text) });
    },
    open(url) {
      post({ op: "open", url: String(url) });
    },
    haptic(kind) {
      post({ op: "haptic", kind: String(kind) });
    },
  });
  Object.defineProperty(window, "OrbitShell", { value: shell, enumerable: false, configurable: false, writable: false });

  const root = document.documentElement;
  let reported = null;
  const report = () => {
    const theme = root.dataset.theme === "dark" ? "dark" : "light";
    if (theme === reported) return;
    reported = theme;
    post({ op: "theme", theme });
  };
  new MutationObserver(report).observe(root, { attributes: true, attributeFilter: ["data-theme"] });
  document.addEventListener("DOMContentLoaded", () => {
    root.style.setProperty("-webkit-text-size-adjust", "100%");
    const viewport = document.querySelector('meta[name="viewport"]');
    if (viewport && !/user-scalable/.test(viewport.content)) {
      viewport.content += ", maximum-scale=1, user-scalable=no";
    }
    report();
  });
})();
