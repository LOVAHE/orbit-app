import AppKit

final class MainWindowController: NSWindowController, NSWindowDelegate {
    let webController: WebController

    init() {
        let webController = WebController()
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1100, height: 760),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        window.title = "Orbit"
        window.titleVisibility = .hidden
        window.titlebarAppearsTransparent = true
        window.tabbingMode = .disallowed
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.contentMinSize = NSSize(width: 420, height: 600)
        window.isReleasedWhenClosed = false
        window.contentView = webController.webView
        window.center()
        window.setFrameAutosaveName("Main")
        self.webController = webController
        super.init(window: window)
        window.delegate = self
        webController.onTheme = { [weak self] theme in self?.apply(theme) }
        webController.onReplace = { [weak window] webView in window?.contentView = webView }
        apply(.system)
    }

    required init?(coder: NSCoder) {
        nil
    }

    func apply(_ theme: PageTheme) {
        window?.backgroundColor = theme.background
        webController.apply(theme)
    }

    @objc func pageBack(_ sender: Any?) {
        webController.goBack()
    }
}
