import Foundation
import OrbitCore

struct CoreError: Error {
    let message: String
}

final class Core {
    static let shared = Core()

    private(set) var port: Int?

    private init() {}

    func start(dataDirectory: URL, dataKey: Data, token: String) -> Result<Int, CoreError> {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let config: [String: String] = [
            "data_dir": dataDirectory.path,
            "data_key": dataKey.base64EncodedString(),
            "token": token,
            "version": version,
            "platform": "ios",
        ]
        guard
            let json = try? JSONSerialization.data(withJSONObject: config),
            let text = String(data: json, encoding: .utf8)
        else {
            return .failure(CoreError(message: "The configuration could not be prepared."))
        }
        let result = Self.read(text.withCString { orbit_start($0) })
        if case .success(let port) = result {
            self.port = port
        }
        return result
    }

    func resume() -> Result<Int, CoreError> {
        let result = Self.read(orbit_resume())
        if case .success(let port) = result {
            self.port = port
        }
        return result
    }

    func stop() {
        guard port != nil else { return }
        orbit_stop()
        port = nil
    }

    private static func read(_ answer: UnsafeMutablePointer<CChar>?) -> Result<Int, CoreError> {
        guard let answer else {
            return .failure(CoreError(message: "Orbit could not start."))
        }
        defer { orbit_free(answer) }
        let data = Data(String(cString: answer).utf8)
        guard let object = try? JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            return .failure(CoreError(message: "Orbit could not start."))
        }
        if let port = object["port"] as? Int {
            return .success(port)
        }
        return .failure(CoreError(message: object["error"] as? String ?? "Orbit could not start."))
    }
}
