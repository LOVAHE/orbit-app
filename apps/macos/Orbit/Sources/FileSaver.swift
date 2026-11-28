import AppKit
import WebKit

@MainActor
final class FileSaver {
    var origin: URL?

    private unowned let webView: WKWebView
    private let session = URLSession(configuration: .ephemeral)

    init(webView: WKWebView) {
        self.webView = webView
    }

    func save(id: String, name: String) {
        guard let origin, !id.isEmpty,
              id.unicodeScalars.allSatisfy({ CharacterSet.alphanumerics.contains($0) || $0 == "-" || $0 == "_" }) else {
            return
        }
        Task {
            do {
                try await download(URL(string: "/api/local/blob/\(id)", relativeTo: origin)!.absoluteURL, name: name)
            } catch {
                present(error)
            }
        }
    }

    private func download(_ url: URL, name: String) async throws {
        let cookies = await withCheckedContinuation { continuation in
            webView.configuration.websiteDataStore.httpCookieStore.getAllCookies { continuation.resume(returning: $0) }
        }
        guard let cookie = cookies.first(where: { $0.name == "orbit_sid" && $0.domain.hasSuffix(url.host ?? "127.0.0.1") }) else {
            throw CoreError(message: "The file could not be fetched from the Orbit core.")
        }
        var request = URLRequest(url: url)
        request.httpShouldHandleCookies = false
        request.setValue("orbit_sid=\(cookie.value)", forHTTPHeaderField: "Cookie")
        let (temporary, response) = try await self.session.download(for: request)
        defer { try? FileManager.default.removeItem(at: temporary) }
        guard (response as? HTTPURLResponse)?.statusCode == 200 else {
            throw CoreError(message: "The file is no longer available. Try saving it again.")
        }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = Self.fileName(name)
        panel.canCreateDirectories = true
        let choice: NSApplication.ModalResponse
        if let window = webView.window {
            choice = await panel.beginSheetModal(for: window)
        } else {
            choice = panel.runModal()
        }
        guard choice == .OK, let destination = panel.url else {
            return
        }
        if FileManager.default.fileExists(atPath: destination.path) {
            try FileManager.default.removeItem(at: destination)
        }
        try FileManager.default.moveItem(at: temporary, to: destination)
    }

    private func present(_ error: Error) {
        let alert = NSAlert(error: error)
        alert.messageText = "The file could not be saved."
        alert.informativeText = error.localizedDescription
        if let window = webView.window {
            alert.beginSheetModal(for: window, completionHandler: nil)
        } else {
            _ = alert.runModal()
        }
    }

    private static func fileName(_ name: String) -> String {
        let cleaned = name
            .components(separatedBy: CharacterSet(charactersIn: "/:").union(.controlCharacters))
            .joined(separator: "-")
            .trimmingCharacters(in: .whitespaces)
        return cleaned.isEmpty ? "download" : cleaned
    }
}
