(() => {
  const host = window.OrbitAndroid;
  if (!host || window.OrbitShell) return;
  const shell = Object.freeze({
    save: (id, name) => host.save(String(id), String(name)),
    copy: text => host.copy(String(text)),
    open: url => host.open(String(url)),
    haptic: kind => host.haptic(String(kind || "tick")),
  });
  Object.defineProperty(window, "OrbitShell", { value: shell, enumerable: false, configurable: false, writable: false });
  const root = document.documentElement;
  if (!root) return;
  try {
    const insets = JSON.parse(host.insets());
    for (const name in insets) root.style.setProperty(name, insets[name] + "px");
  } catch (e) {}
  let reported = null;
  const report = () => {
    const theme = root.dataset.theme;
    if ((theme === "dark" || theme === "light") && theme !== reported) {
      reported = theme;
      host.theme(theme);
    }
  };
  new MutationObserver(report).observe(root, { attributes: true, attributeFilter: ["data-theme"] });
  report();
})();
