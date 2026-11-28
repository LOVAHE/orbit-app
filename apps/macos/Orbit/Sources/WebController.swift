import AppKit
import WebKit

@MainActor
final class WebController: NSObject {
    private(set) var webView: OrbitWebView
    var onTheme: ((PageTheme) -> Void)?
    var onReplace: ((OrbitWebView) -> Void)?
    var onCrash: (() -> Void)?

    private var origin: URL?
    private var theme: PageTheme?
    private let fileSaver: FileSaver

    override init() {
        webView = Self.makeWebView()
        fileSaver = FileSaver()
        super.init()
        attach(webView)
    }

    func replaceWebView() {
        let old = webView
        old.stopLoading()
        old.navigationDelegate = nil
        old.uiDelegate = nil
        old.onBack = nil
        old.configuration.userContentController.removeScriptMessageHandler(forName: ShellScript.channel)
        old.configuration.userContentController.removeAllUserScripts()
        old.removeFromSuperview()
        origin = nil
        fileSaver.origin = nil
        webView = Self.makeWebView()
        attach(webView)
        if let theme {
            apply(theme)
        }
        onReplace?(webView)
    }

    func reloadPage() {
        guard let origin else {
            return
        }
        webView.load(URLRequest(url: URL(string: "/app/", relativeTo: origin)!.absoluteURL))
    }

    private static func makeWebView() -> OrbitWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .default()
        configuration.userContentController.addUserScript(
            WKUserScript(source: ShellScript.source, injectionTime: .atDocumentStart, forMainFrameOnly: true)
        )
        let webView = OrbitWebView(frame: .zero, configuration: configuration)
        webView.allowsMagnification = false
        webView.allowsBackForwardNavigationGestures = false
        webView.allowsLinkPreview = false
        webView.alphaValue = 0
        #if DEBUG
        if #available(macOS 13.3, *) {
            webView.isInspectable = true
        }
        #endif
        return webView
    }

    private func attach(_ webView: OrbitWebView) {
        webView.configuration.userContentController.add(ScriptMessageProxy(target: self), name: ShellScript.channel)
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.onBack = { [weak self] in self?.goBack() }
        fileSaver.webView = webView
    }

    func load(port: Int, token: String) {
        let origin = URL(string: "http://127.0.0.1:\(port)")!
        self.origin = origin
        fileSaver.origin = origin
        webView.load(URLRequest(url: URL(string: "/enter?k=\(token)", relativeTo: origin)!.absoluteURL))
    }

    func apply(_ theme: PageTheme) {
        self.theme = theme
        webView.underPageBackgroundColor = theme.background
    }

    func goBack() {
        guard origin != nil else {
            return
        }
        webView.evaluateJavaScript(ShellScript.back, completionHandler: nil)
    }

    func dispatchResume() {
        guard origin != nil else {
            return
        }
        webView.evaluateJavaScript(ShellScript.resume, completionHandler: nil)
    }

    private func isLocal(_ url: URL) -> Bool {
        guard let origin else {
            return false
        }
        return url.scheme?.lowercased() == "http" && url.host == origin.host && url.port == origin.port
    }

    private func isLocal(_ origin: WKSecurityOrigin) -> Bool {
        guard let local = self.origin else {
            return false
        }
        return origin.protocol == "http" && origin.host == local.host && origin.port == local.port
    }

    private func reveal() {
        guard webView.alphaValue < 1 else {
            return
        }
        NSAnimationContext.runAnimationGroup { context in
            context.duration = 0.2
            self.webView.animator().alphaValue = 1
        }
    }

    fileprivate func receive(_ message: WKScriptMessage) {
        guard message.frameInfo.isMainFrame, isLocal(message.frameInfo.securityOrigin),
              let body = message.body as? [String: Any], let op = body["op"] as? String else {
            return
        }
        switch op {
        case "save":
            if let id = body["id"] as? String, let name = body["name"] as? String {
                fileSaver.save(id: id, name: name)
            }
        case "copy":
            if let text = body["text"] as? String {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        case "open":
            if let text = body["url"] as? String, let url = URL(string: text) {
                ExternalLink.open(url)
            }
        case "haptic":
            Haptics.perform(body["kind"] as? String ?? "tick")
        case "theme":
            if let value = body["value"] as? String, let theme = PageTheme(rawValue: value) {
                onTheme?(theme)
            }
        default:
            break
        }
    }
}

extension WebController: WKNavigationDelegate {
    func webView(_ webView: WKWebView, decidePolicyFor navigationAction: WKNavigationAction) async -> WKNavigationActionPolicy {
        guard let url = navigationAction.request.url else {
            return .cancel
        }
        if isLocal(url) {
            return .allow
        }
        if let frame = navigationAction.targetFrame, !frame.isMainFrame,
           ["about", "blob", "data"].contains(url.scheme?.lowercased() ?? "") {
            return .allow
        }
        ExternalLink.open(url)
        return .cancel
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        reveal()
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation!, withError error: Error) {
        reveal()
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        guard webView === self.webView, origin != nil else {
            return
        }
        onCrash?()
    }
}

extension WebController: WKUIDelegate {
    func webView(_ webView: WKWebView, createWebViewWith configuration: WKWebViewConfiguration, for navigationAction: WKNavigationAction, windowFeatures: WKWindowFeatures) -> WKWebView? {
        if let url = navigationAction.request.url {
            if isLocal(url) {
                webView.load(navigationAction.request)
            } else {
                ExternalLink.open(url)
            }
        }
        return nil
    }

    func webView(_ webView: WKWebView, runOpenPanelWith parameters: WKOpenPanelParameters, initiatedByFrame frame: WKFrameInfo) async -> [URL]? {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.canChooseDirectories = parameters.allowsDirectories
        panel.canChooseFiles = true
        let response: NSApplication.ModalResponse
        if let window = webView.window {
            response = await panel.beginSheetModal(for: window)
        } else {
            response = panel.runModal()
        }
        return response == .OK ? panel.urls : nil
    }
}

private final class ScriptMessageProxy: NSObject, WKScriptMessageHandler {
    private weak var target: WebController?

    init(target: WebController) {
        self.target = target
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        MainActor.assumeIsolated {
            target?.receive(message)
        }
    }
}
