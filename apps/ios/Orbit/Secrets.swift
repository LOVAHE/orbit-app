import Foundation
import Security

enum Secrets {
    static func randomBytes(count: Int) -> Data? {
        var data = Data(count: count)
        let status = data.withUnsafeMutableBytes { buffer in
            SecRandomCopyBytes(kSecRandomDefault, count, buffer.baseAddress!)
        }
        return status == errSecSuccess ? data : nil
    }

    static func launchToken() -> String? {
        randomBytes(count: 32).map { data in
            data.base64EncodedString()
                .replacingOccurrences(of: "+", with: "-")
                .replacingOccurrences(of: "/", with: "_")
                .replacingOccurrences(of: "=", with: "")
        }
    }
}

enum DataKey {
    struct Failure: Error {
        let status: OSStatus

        var message: String {
            let text = SecCopyErrorMessageString(status, nil) as String? ?? "OSStatus \(status)"
            return "The keychain could not be used: \(text)"
        }
    }

    private static let service = "io.drypeng.orbit"
    private static let account = "data-key"

    private static var baseQuery: [CFString: Any] {
        [
            kSecClass: kSecClassGenericPassword,
            kSecAttrService: service,
            kSecAttrAccount: account,
            kSecAttrSynchronizable: false,
        ]
    }

    static func read() -> Result<Data?, Failure> {
        var query = baseQuery
        query[kSecReturnData] = true
        query[kSecMatchLimit] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        switch status {
        case errSecSuccess:
            guard let data = item as? Data, data.count == 32 else { return .success(nil) }
            return .success(data)
        case errSecItemNotFound:
            return .success(nil)
        default:
            return .failure(Failure(status: status))
        }
    }

    static func create() -> Result<Data, Failure> {
        guard let key = Secrets.randomBytes(count: 32) else {
            return .failure(Failure(status: errSecAllocate))
        }
        let deleted = SecItemDelete(baseQuery as CFDictionary)
        guard deleted == errSecSuccess || deleted == errSecItemNotFound else {
            return .failure(Failure(status: deleted))
        }
        var attributes = baseQuery
        attributes[kSecAttrAccessible] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        attributes[kSecValueData] = key
        let status = SecItemAdd(attributes as CFDictionary, nil)
        guard status == errSecSuccess else {
            return .failure(Failure(status: status))
        }
        return .success(key)
    }
}
