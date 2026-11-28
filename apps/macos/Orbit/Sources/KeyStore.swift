import Foundation
import Security

struct KeychainError: LocalizedError {
    let status: OSStatus

    var errorDescription: String? {
        let detail = SecCopyErrorMessageString(status, nil) as String? ?? "error \(status)"
        return "The keychain could not be used: \(detail)"
    }
}

struct KeyStore {
    private let service = "io.drypeng.orbit"
    private let account = "data-key"

    func read() throws -> Data? {
        switch copy(dataProtection: true) {
        case .success(let data):
            return data
        case .failure(let error) where error.status == errSecMissingEntitlement:
            return try copy(dataProtection: false).get()
        case .failure(let error):
            throw error
        }
    }

    func store(_ key: Data) throws {
        delete()
        var status = add(key, dataProtection: true)
        if status == errSecMissingEntitlement {
            status = add(key, dataProtection: false)
        }
        guard status == errSecSuccess else {
            throw KeychainError(status: status)
        }
    }

    func delete() {
        _ = SecItemDelete(query(dataProtection: true) as CFDictionary)
        _ = SecItemDelete(query(dataProtection: false) as CFDictionary)
    }

    private func query(dataProtection: Bool) -> [String: Any] {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
        if dataProtection {
            query[kSecUseDataProtectionKeychain as String] = true
            query[kSecAttrSynchronizable as String] = false
        }
        return query
    }

    private func copy(dataProtection: Bool) -> Result<Data?, KeychainError> {
        var query = query(dataProtection: dataProtection)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var result: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        switch status {
        case errSecSuccess:
            return .success(result as? Data)
        case errSecItemNotFound:
            return .success(nil)
        default:
            return .failure(KeychainError(status: status))
        }
    }

    private func add(_ key: Data, dataProtection: Bool) -> OSStatus {
        var attributes = query(dataProtection: dataProtection)
        attributes[kSecValueData as String] = key
        attributes[kSecAttrLabel as String] = "Orbit data key"
        if dataProtection {
            attributes[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
        }
        return SecItemAdd(attributes as CFDictionary, nil)
    }
}
