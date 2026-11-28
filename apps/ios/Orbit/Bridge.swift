import UIKit
import WebKit

@MainActor
final class Bridge: NSObject, WKScriptMessageHandler {
    static let name = "orbit"

    weak var controller: WebViewController?
    private var exportDirectory: URL?

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard
            let controller,
            message.frameInfo.isMainFrame,
            controller.isCoreOrigin(message.frameInfo.securityOrigin),
            let body = message.body as? [String: Any],
            let op = body["op"] as? String
        else { return }
        switch op {
        case "save":
            if let id = body["id"] as? String, let name = body["name"] as? String {
                save(id: id, name: name)
            }
        case "copy":
            if let text = body["text"] as? String {
                UIPasteboard.general.string = text
            }
        case "open":
            if let text = body["url"] as? String, let url = URL(string: text) {
                openExternally(url)
            }
        case "haptic":
            haptic(body["kind"] as? String ?? "tick")
        case "theme":
            controller.apply(body["theme"] as? String == "dark" ? .dark : .light)
        default:
            break
        }
    }

    func openExternally(_ url: URL) {
        guard let scheme = url.scheme?.lowercased(), scheme == "http" || scheme == "https" else { return }
        UIApplication.shared.open(url)
    }

    private func haptic(_ kind: String) {
        switch kind {
        case "ok":
            UINotificationFeedbackGenerator().notificationOccurred(.success)
        case "warn":
            UINotificationFeedbackGenerator().notificationOccurred(.warning)
        default:
            UIImpactFeedbackGenerator(style: .light).impactOccurred()
        }
    }

    private func save(id: String, name: String) {
        guard
            let controller,
            let webView = controller.webView,
            let port = Core.shared.port,
            id.range(of: "^[A-Za-z0-9_-]{1,128}$", options: .regularExpression) != nil,
            let url = URL(string: "http://127.0.0.1:\(port)/api/local/blob/\(id)")
        else { return }
        let cookieStore = webView.configuration.websiteDataStore.httpCookieStore
        Task {
            let cookies = await cookieStore.allCookies()
            guard let cookie = cookies.first(where: { $0.name == "orbit_sid" && $0.domain == "127.0.0.1" }) else {
                reportSaveFailure()
                return
            }
            if let file = await download(url, cookie: cookie.value, name: name) {
                export(file)
            } else {
                reportSaveFailure()
            }
        }
    }

    private func download(_ url: URL, cookie: String, name: String) async -> URL? {
        var request = URLRequest(url: url)
        request.httpShouldHandleCookies = false
        request.setValue("orbit_sid=\(cookie)", forHTTPHeaderField: "Cookie")
        let session = URLSession(configuration: .ephemeral)
        defer { session.finishTasksAndInvalidate() }
        guard let result = try? await session.download(for: request) else { return nil }
        let (location, response) = result
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            try? FileManager.default.removeItem(at: location)
            return nil
        }
        return keep(location, name: name)
    }

    private func keep(_ location: URL, name: String) -> URL? {
        let directory = FileManager.default.temporaryDirectory
            .appendingPathComponent("Exports", isDirectory: true)
            .appendingPathComponent(UUID().uuidString, isDirectory: true)
        let file = directory.appendingPathComponent(Self.fileName(name))
        do {
            try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
            try FileManager.default.moveItem(at: location, to: file)
            return file
        } catch {
            try? FileManager.default.removeItem(at: directory)
            return nil
        }
    }

    private func export(_ file: URL) {
        guard let controller else { return }
        discardExport()
        exportDirectory = file.deletingLastPathComponent()
        let picker = UIDocumentPickerViewController(forExporting: [file], asCopy: true)
        picker.delegate = self
        controller.presentOnTop(picker)
    }

    private func discardExport() {
        if let exportDirectory {
            try? FileManager.default.removeItem(at: exportDirectory)
        }
        exportDirectory = nil
    }

    private func reportSaveFailure() {
        let alert = UIAlertController(
            title: "Couldn’t Save the File",
            message: "The file is no longer available. Try again from Orbit.",
            preferredStyle: .alert
        )
        alert.addAction(UIAlertAction(title: "OK", style: .default))
        controller?.presentOnTop(alert)
    }

    private static func fileName(_ name: String) -> String {
        let cleaned = name
            .components(separatedBy: CharacterSet(charactersIn: "/\\:").union(.controlCharacters))
            .joined(separator: "-")
            .trimmingCharacters(in: CharacterSet.whitespacesAndNewlines.union(CharacterSet(charactersIn: ".")))
        return cleaned.isEmpty ? "download" : String(cleaned.prefix(200))
    }
}

extension Bridge: UIDocumentPickerDelegate {
    func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
        discardExport()
    }

    func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
        discardExport()
    }
}
