import AppKit
import WebKit

@main
@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate {
    private var windowController: MainWindowController?
    private var running = false
    private var resuming = false
    private var crashed = false
    private var directory: URL?
    private var key: Data?

    static func main() {
        let application = NSApplication.shared
        let delegate = AppDelegate()
        application.delegate = delegate
        withExtendedLifetime(delegate) {
            application.run()
        }
    }

    func applicationWillFinishLaunching(_ notification: Notification) {
        NSApp.mainMenu = MainMenu.make()
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        if activateRunningInstance() {
            NSApp.terminate(nil)
            return
        }
        let controller = MainWindowController()
        controller.webController.onCrash = { [weak self] in self?.check(afterCrash: true) }
        windowController = controller
        controller.showWindow(nil)
        activate()
        NotificationCenter.default.addObserver(self, selector: #selector(resume), name: NSApplication.didBecomeActiveNotification, object: nil)
        NSWorkspace.shared.notificationCenter.addObserver(self, selector: #selector(resume), name: NSWorkspace.didWakeNotification, object: nil)
        Task { await launch() }
    }

    func applicationWillTerminate(_ notification: Notification) {
        if running {
            Core.stop()
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        true
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        windowController?.showWindow(nil)
        return true
    }

    func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool {
        true
    }

    private func launch() async {
        guard windowController != nil else {
            return
        }
        do {
            let directory = try DataDirectory.url()
            guard let key = try await dataKey(for: directory) else {
                NSApp.terminate(nil)
                return
            }
            self.directory = directory
            self.key = key
            try start()
        } catch {
            fail(error)
        }
    }

    private func start() throws {
        guard let controller = windowController, let directory, let key else {
            return
        }
        let token = Secrets.token()
        let port = try Core.start(dataDirectory: directory, dataKey: key, token: token)
        running = true
        controller.webController.load(port: port, token: token)
    }

    private func restart() {
        windowController?.webController.replaceWebView()
        Core.stop()
        running = false
        do {
            try start()
        } catch {
            fail(error)
        }
    }

    private func dataKey(for directory: URL) async throws -> Data? {
        let store = KeyStore()
        if let key = try store.read(), key.count == 32 {
            return key
        }
        if DataDirectory.holdsData(directory) {
            guard confirmStartOver() else {
                return nil
            }
            try DataDirectory.erase(directory)
            await WKWebsiteDataStore.default().removeData(ofTypes: WKWebsiteDataStore.allWebsiteDataTypes(), modifiedSince: .distantPast)
        }
        let key = Secrets.randomBytes(32)
        try store.store(key)
        return key
    }

    private func confirmStartOver() -> Bool {
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = "Orbit can't open its saved data."
        alert.informativeText = "The key that protects your saved servers and sign-ins is no longer in the keychain, so they can't be read. You can start over, which erases them, or quit and keep them."
        let startOver = alert.addButton(withTitle: "Start Over")
        startOver.hasDestructiveAction = true
        alert.addButton(withTitle: "Quit")
        return alert.runModal() == .alertFirstButtonReturn
    }

    private func fail(_ error: Error) {
        let alert = NSAlert()
        alert.alertStyle = .critical
        alert.messageText = "Orbit couldn't start."
        alert.informativeText = error.localizedDescription
        alert.addButton(withTitle: "Quit")
        _ = alert.runModal()
        NSApp.terminate(nil)
    }

    @objc private func resume() {
        check(afterCrash: false)
    }

    private func check(afterCrash: Bool) {
        if afterCrash {
            crashed = true
        }
        guard running, !resuming else {
            return
        }
        resuming = true
        Task.detached {
            let resumed = (try? Core.resume()) != nil
            await MainActor.run {
                self.resuming = false
                let reload = self.crashed
                self.crashed = false
                guard let webController = self.windowController?.webController else {
                    return
                }
                if !resumed {
                    self.restart()
                } else if reload {
                    webController.reloadPage()
                } else {
                    webController.dispatchResume()
                }
            }
        }
    }

    private func activateRunningInstance() -> Bool {
        guard let identifier = Bundle.main.bundleIdentifier else {
            return false
        }
        let current = NSRunningApplication.current.processIdentifier
        guard let other = NSRunningApplication.runningApplications(withBundleIdentifier: identifier)
            .first(where: { $0.processIdentifier != current }) else {
            return false
        }
        other.activate(options: [.activateAllWindows])
        return true
    }

    private func activate() {
        if #available(macOS 14, *) {
            NSApp.activate()
        } else {
            NSApp.activate(ignoringOtherApps: true)
        }
    }
}
