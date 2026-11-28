import UIKit
import WebKit

final class WebViewController: UIViewController {
    private(set) var webView: WKWebView?
    private var theme = Theme.light
    private var launched = false
    private var entered = false
    private var entryURL: URL?
    private var suspended = false
    private var backgroundTask = UIBackgroundTaskIdentifier.invalid
    private var graceTimer: DispatchWorkItem?
    private static let backgroundGrace: TimeInterval = 20
    lazy var bridge = Bridge()

    override var preferredStatusBarStyle: UIStatusBarStyle {
        theme.statusBarStyle
    }

    override func loadView() {
        view = UIView()
        bridge.controller = self
        makeWebView()
        apply(Theme(UITraitCollection.current.userInterfaceStyle))
    }

    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !launched else { return }
        launched = true
        launch()
    }

    override func buildMenu(with builder: UIMenuBuilder) {
        super.buildMenu(with: builder)
        builder.remove(menu: .lookup)
        builder.remove(menu: .share)
    }

    func apply(_ theme: Theme) {
        self.theme = theme
        let color = theme.background
        view.backgroundColor = color
        webView?.backgroundColor = color
        webView?.scrollView.backgroundColor = color
        webView?.underPageBackgroundColor = color
        setNeedsStatusBarAppearanceUpdate()
    }

    func resume() {
        cancelGrace()
        if suspended {
            suspended = false
            endBackgroundTask()
            makeWebView()
            launch()
            return
        }
        endBackgroundTask()
        guard Core.shared.port != nil else { return }
        switch Core.shared.resume() {
        case .success:
            webView?.evaluateJavaScript("window.dispatchEvent(new Event(\"orbit:resume\"))")
        case .failure:
            restart()
        }
    }

    func enterBackground() {
        guard Core.shared.port != nil, backgroundTask == .invalid else { return }
        backgroundTask = UIApplication.shared.beginBackgroundTask(withName: "Orbit") { [weak self] in
            self?.suspendCore()
        }
        guard backgroundTask != .invalid else {
            suspendCore()
            return
        }
        let timer = DispatchWorkItem { [weak self] in
            self?.suspendCore()
        }
        graceTimer = timer
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.backgroundGrace, execute: timer)
    }

    func goBack() {
        webView?.evaluateJavaScript("window.OrbitPage ? window.OrbitPage.back() : false")
    }

    func isCoreOrigin(_ url: URL) -> Bool {
        guard let port = Core.shared.port else { return false }
        return url.scheme == "http" && url.host == "127.0.0.1" && url.port == port
    }

    func isCoreOrigin(_ origin: WKSecurityOrigin) -> Bool {
        guard let port = Core.shared.port else { return false }
        return origin.protocol == "http" && origin.host == "127.0.0.1" && origin.port == port
    }

    func pageDidFinish() {
        guard let url = webView?.url, isCoreOrigin(url) else { return }
        if url.path.hasPrefix("/app") {
            entered = true
        }
    }

    func pageDidFail(_ error: Error) {
        guard !suspended else { return }
        let error = error as NSError
        let unreachable: Set<Int> = [
            NSURLErrorCannotConnectToHost,
            NSURLErrorNetworkConnectionLost,
            NSURLErrorTimedOut,
        ]
        guard error.domain == NSURLErrorDomain, unreachable.contains(error.code) else { return }
        showFailure(error.localizedDescription)
    }

    func reloadAfterCrash() {
        guard !suspended, Core.shared.port != nil else { return }
        guard case .success(let port) = Core.shared.resume() else {
            restart()
            return
        }
        if !entered, let entryURL {
            webView?.load(URLRequest(url: entryURL))
        } else if let url = URL(string: "http://127.0.0.1:\(port)/app/") {
            webView?.load(URLRequest(url: url))
        }
    }

    func presentOnTop(_ viewController: UIViewController) {
        var presenter: UIViewController = self
        while let next = presenter.presentedViewController {
            presenter = next
        }
        presenter.present(viewController, animated: true)
    }

    private func launch() {
        let directory: URL
        do {
            directory = try Storage.dataDirectory()
        } catch {
            showFailure(error.localizedDescription)
            return
        }
        switch DataKey.read() {
        case .success(let key?):
            start(directory: directory, key: key)
        case .success(nil):
            if Storage.holdsData(directory) {
                showLostKey(directory: directory)
            } else {
                createKeyAndStart(directory: directory)
            }
        case .failure(let failure):
            showFailure(failure.message)
        }
    }

    private func createKeyAndStart(directory: URL) {
        switch DataKey.create() {
        case .success(let key):
            start(directory: directory, key: key)
        case .failure(let failure):
            showFailure(failure.message)
        }
    }

    private func start(directory: URL, key: Data) {
        guard let token = Secrets.launchToken() else {
            showFailure("A secure random token could not be created.")
            return
        }
        switch Core.shared.start(dataDirectory: directory, dataKey: key, token: token) {
        case .success(let port):
            guard let url = URL(string: "http://127.0.0.1:\(port)/enter?k=\(token)") else { return }
            entryURL = url
            entered = false
            (webView ?? makeWebView()).load(URLRequest(url: url))
        case .failure(let error):
            showFailure(error.message)
        }
    }

    private func restart() {
        discardWebView()
        makeWebView()
        Core.shared.stop()
        launch()
    }

    private func suspendCore() {
        cancelGrace()
        if !suspended {
            discardWebView()
            Core.shared.stop()
            suspended = true
            entered = false
            entryURL = nil
        }
        endBackgroundTask()
    }

    @discardableResult
    private func makeWebView() -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .default()
        configuration.dataDetectorTypes = []
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        if let script = Self.shellScript() {
            configuration.userContentController.addUserScript(
                WKUserScript(source: script, injectionTime: .atDocumentStart, forMainFrameOnly: true)
            )
        }
        configuration.userContentController.add(bridge, name: Bridge.name)

        let webView = WKWebView(frame: .zero, configuration: configuration)
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.allowsLinkPreview = false
        webView.allowsBackForwardNavigationGestures = false
        webView.isOpaque = false
        webView.scrollView.contentInsetAdjustmentBehavior = .never
        webView.scrollView.bounces = false
        webView.scrollView.alwaysBounceVertical = false
        webView.scrollView.alwaysBounceHorizontal = false
        #if DEBUG
        if #available(iOS 16.4, *) {
            webView.isInspectable = true
        }
        #endif

        let edgePan = UIScreenEdgePanGestureRecognizer(target: self, action: #selector(edgePanned(_:)))
        edgePan.edges = .left
        edgePan.delegate = self
        webView.addGestureRecognizer(edgePan)

        let color = theme.background
        webView.backgroundColor = color
        webView.scrollView.backgroundColor = color
        webView.underPageBackgroundColor = color

        webView.translatesAutoresizingMaskIntoConstraints = false
        view.addSubview(webView)
        NSLayoutConstraint.activate([
            webView.topAnchor.constraint(equalTo: view.topAnchor),
            webView.bottomAnchor.constraint(equalTo: view.bottomAnchor),
            webView.leadingAnchor.constraint(equalTo: view.leadingAnchor),
            webView.trailingAnchor.constraint(equalTo: view.trailingAnchor),
        ])
        self.webView = webView
        return webView
    }

    private func discardWebView() {
        guard let webView else { return }
        self.webView = nil
        webView.stopLoading()
        webView.navigationDelegate = nil
        webView.uiDelegate = nil
        let content = webView.configuration.userContentController
        content.removeScriptMessageHandler(forName: Bridge.name)
        content.removeAllUserScripts()
        webView.removeFromSuperview()
    }

    private func cancelGrace() {
        graceTimer?.cancel()
        graceTimer = nil
    }

    private func endBackgroundTask() {
        guard backgroundTask != .invalid else { return }
        UIApplication.shared.endBackgroundTask(backgroundTask)
        backgroundTask = .invalid
    }

    private func showFailure(_ message: String) {
        let alert = UIAlertController(title: "Orbit Couldn’t Start", message: message, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "Try Again", style: .default) { [weak self] _ in
            self?.restart()
        })
        presentOnTop(alert)
    }

    private func showLostKey(directory: URL) {
        let alert = UIAlertController(
            title: "Orbit Can’t Unlock Its Data",
            message: "The key that protects your servers and sign-ins on this device is no longer in the keychain, so the saved data can’t be read. You can erase it and start over, or quit.",
            preferredStyle: .alert
        )
        alert.addAction(UIAlertAction(title: "Start Over", style: .destructive) { [weak self] _ in
            self?.startOver(directory: directory)
        })
        alert.addAction(UIAlertAction(title: "Quit", style: .cancel) { _ in
            exit(0)
        })
        presentOnTop(alert)
    }

    private func startOver(directory: URL) {
        do {
            try Storage.erase(directory)
        } catch {
            showFailure(error.localizedDescription)
            return
        }
        let store = WKWebsiteDataStore.default()
        store.removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast) { [weak self] in
            guard let self else { return }
            do {
                let directory = try Storage.dataDirectory()
                self.createKeyAndStart(directory: directory)
            } catch {
                self.showFailure(error.localizedDescription)
            }
        }
    }

    @objc private func edgePanned(_ recognizer: UIScreenEdgePanGestureRecognizer) {
        guard recognizer.state == .ended else { return }
        let distance = recognizer.translation(in: view).x
        let velocity = recognizer.velocity(in: view).x
        if distance > 60 || velocity > 500 {
            goBack()
        }
    }

    private static func shellScript() -> String? {
        guard let url = Bundle.main.url(forResource: "shell", withExtension: "js") else { return nil }
        return try? String(contentsOf: url, encoding: .utf8)
    }
}

extension WebViewController: UIGestureRecognizerDelegate {
    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith otherGestureRecognizer: UIGestureRecognizer
    ) -> Bool {
        true
    }
}
