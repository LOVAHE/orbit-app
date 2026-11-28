import Foundation

enum ShellScript {
    static let channel = "orbitShell"

    static let source = """
    (() => {
      const handler = window.webkit && window.webkit.messageHandlers && window.webkit.messageHandlers.\(channel);
      if (!handler) return;
      const post = message => handler.postMessage(message);
      const shell = Object.freeze({
        save: (id, name) => post({ op: "save", id: String(id), name: String(name) }),
        copy: text => post({ op: "copy", text: String(text) }),
        open: url => post({ op: "open", url: String(url) }),
        haptic: kind => post({ op: "haptic", kind: String(kind || "tick") }),
      });
      Object.defineProperty(window, "OrbitShell", { value: shell, enumerable: true });
      const dark = matchMedia("(prefers-color-scheme: dark)");
      let theme = null;
      const report = () => {
        const root = document.documentElement;
        const value = (root && root.dataset.theme) || (dark.matches ? "dark" : "light");
        if (value === theme) return;
        theme = value;
        post({ op: "theme", value });
      };
      new MutationObserver(report).observe(document, { attributes: true, attributeFilter: ["data-theme"], subtree: true });
      dark.addEventListener("change", report);
      report();
    })();
    """

    static let back = "window.OrbitPage && typeof window.OrbitPage.back === \"function\" ? window.OrbitPage.back() === true : false"

    static let resume = "window.dispatchEvent(new Event(\"orbit:resume\"));"
}
