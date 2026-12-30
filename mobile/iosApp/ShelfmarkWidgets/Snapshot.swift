import Foundation
import Security

struct Snapshot: Codable, Equatable {
    struct Book: Codable, Equatable {
        let id: Int64
        let title: String
        let byline: String
        let text: String
        let detail: String
        let fraction: Double
        let listens: Bool
        let paint: Int64
        let cover: Data?

        var link: URL { URL(string: "shelfmark://\(listens ? "listen" : "read")/\(id)")! }
    }

    struct Day: Codable, Equatable {
        let start: Date
        let time: String
        let aim: String?
        let part: Double
        let row: String?
    }

    struct Colors: Codable, Equatable {
        let surface: Int64
        let ink: Int64
        let muted: Int64
        let line: Int64
        let accent: Int64
    }

    let hasAccount: Bool
    let book: Book?
    let days: [Day]
    let light: Colors
    let dark: Colors

    static let insights = URL(string: "shelfmark://insights")!

    private static let item: [CFString: Any] = [
        kSecClass: kSecClassGenericPassword,
        kSecAttrService: "app.shelfmark.ios",
        kSecAttrAccount: "widgets",
    ]

    static func load() -> Snapshot? {
        var found: CFTypeRef?
        let query = item.merging([kSecReturnData: true]) { $1 }
        guard SecItemCopyMatching(query as CFDictionary, &found) == errSecSuccess, let data = found as? Data else { return nil }
        return try? JSONDecoder().decode(Snapshot.self, from: data)
    }

    func save() {
        guard let data = try? JSONEncoder().encode(self) else { return }
        let change = [kSecValueData: data] as CFDictionary
        guard SecItemUpdate(Self.item as CFDictionary, change) == errSecItemNotFound else { return }
        let added = Self.item.merging([
            kSecValueData: data,
            kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]) { $1 }
        SecItemAdd(added as CFDictionary, nil)
    }
}
