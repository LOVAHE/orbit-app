(() => {
  const host = window.OrbitAndroid;
  if (!host || window.OrbitShell) return;
  const send = message => host.postMessage(JSON.stringify(message));
  const shell = Object.freeze({
    save: (id, name) => send({ op: "save", id: String(id), name: String(name) }),
    copy: text => send({ op: "copy", text: String(text) }),
    open: url => send({ op: "open", url: String(url) }),
    haptic: kind => send({ op: "haptic", kind: String(kind || "tick") }),
  });
  Object.defineProperty(window, "OrbitShell", { value: shell, enumerable: false, configurable: false, writable: false });
  const root = document.documentElement;
  if (!root) return;
  host.addEventListener("message", event => {
    try {
      const insets = JSON.parse(event.data);
      for (const name in insets) root.style.setProperty(name, insets[name] + "px");
    } catch (e) {}
  });
  send({ op: "insets" });
  let reported = null;
  const report = () => {
    const theme = root.dataset.theme;
    if ((theme === "dark" || theme === "light") && theme !== reported) {
      reported = theme;
      send({ op: "theme", name: theme });
    }
  };
  new MutationObserver(report).observe(root, { attributes: true, attributeFilter: ["data-theme"] });
  report();
})();
