import Foundation
import OrbitCore

struct CoreError: LocalizedError {
    let message: String

    var errorDescription: String? { message }
}

enum Core {
    static func start(dataDirectory: URL, dataKey: Data, token: String) throws -> Int {
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
        let config: [String: String] = [
            "data_dir": dataDirectory.path,
            "data_key": dataKey.base64EncodedString(),
            "token": token,
            "version": version,
            "platform": "macos",
        ]
        let json = try JSONSerialization.data(withJSONObject: config, options: [.withoutEscapingSlashes])
        let text = String(decoding: json, as: UTF8.self)
        return try port(from: text.withCString { orbit_start($0) })
    }

    static func resume() throws -> Int {
        try port(from: orbit_resume())
    }

    static func stop() {
        orbit_stop()
    }

    private static func port(from answer: UnsafeMutablePointer<CChar>?) throws -> Int {
        guard let answer else {
            throw CoreError(message: "The Orbit core did not answer.")
        }
        defer { orbit_free(answer) }
        let data = Data(String(cString: answer).utf8)
        let object = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
        if let port = object?["port"] as? Int {
            return port
        }
        throw CoreError(message: object?["error"] as? String ?? "The Orbit core gave an answer that could not be read.")
    }
}
