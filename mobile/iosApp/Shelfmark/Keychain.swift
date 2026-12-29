import Foundation
import Security
import Shared

final class Keychain: NSObject, Vault {
    private let item: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword,
        kSecAttrService: "app.shelfmark.ios",
        kSecAttrAccount: "account",
    ]

    func load() -> String? {
        var found: CFTypeRef?
        let query = item.merging([kSecReturnData: true]) { $1 }
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return String(data: data, encoding: .utf8)
    }

    func save(text: String?) {
        SecItemDelete(item as CFDictionary)
        guard let text else { return }
        let added = item.merging([
            kSecValueData: Data(text.utf8),
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]) { $1 }
        SecItemAdd(added as CFDictionary, nil)
    }
}
