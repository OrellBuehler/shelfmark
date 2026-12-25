import Combine
import Security
import Shared
import UIKit

@MainActor
final class Model: ObservableObject {
    @Published private(set) var account: Account?
    @Published private(set) var books: [Entry]?
    @Published private(set) var choices: [Choice] = []
    @Published private(set) var filter: Filter
    @Published private(set) var problem: Problem?
    @Published private(set) var spots: [KotlinLong: Spot] = [:]
    @Published private(set) var marks: [KotlinLong: [Marking]] = [:]
    @Published private(set) var stats: Stats?
    @Published private(set) var downloads: [KotlinLong: KotlinFloat] = [:]
    let catalog: Catalog
    let library: Library
    private let covers = NSCache<NSString, UIImage>()

    init() {
        var folder = URL.applicationSupportDirectory.appending(path: "Books")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        let catalog = IosKt.openCatalog(
            vault: Keychain(),
            books: folder.path,
            covers: URL.cachesDirectory.appending(path: "Covers").path
        )
        self.catalog = catalog
        library = Library(folder: folder)
        filter = catalog.filter.value
        account = catalog.account.value
        covers.countLimit = 200
        Task { for await account in catalog.account { self.account = account } }
        Task { for await books in catalog.shown { self.books = books } }
        Task { for await choices in catalog.choices { self.choices = choices } }
        Task { for await filter in catalog.filter { self.filter = filter } }
        Task { for await problem in catalog.problem { self.problem = problem } }
        Task { for await spots in catalog.spots { self.spots = spots } }
        Task { for await marks in catalog.marks { self.marks = marks } }
        Task { for await stats in catalog.stats { self.stats = stats } }
        Task { for await downloads in catalog.downloads { self.downloads = downloads } }
    }

    func show(search: String? = nil, order: Order? = nil, downloaded: Bool? = nil) {
        catalog.show(filter: Filter(
            search: search ?? filter.search,
            order: order ?? filter.order,
            downloaded: downloaded ?? filter.downloaded,
            pick: filter.pick
        ))
    }

    func refresh() async {
        if account?.signedIn == true { _ = try? await catalog.refresh() }
    }

    func progress(of id: Int64) -> Double? {
        downloads[KotlinLong(value: id)]?.doubleValue
    }

    func open(_ book: Book, dark: Bool) async -> OpenBook? {
        await library.open(book, place: spots[KotlinLong(value: book.id)]?.place, dark: dark)
    }

    func readyCover(_ entry: Entry, width: Int32) -> UIImage? {
        covers.object(forKey: key(entry, width))
    }

    func cover(_ entry: Entry, width: Int32) async -> UIImage? {
        if let ready = readyCover(entry, width: width) { return ready }
        guard
            let path = try? await catalog.cover(entry: entry, width: width),
            let image = await UIImage(contentsOfFile: path)?.byPreparingForDisplay()
        else { return nil }
        covers.setObject(image, forKey: key(entry, width))
        return image
    }

    private func key(_ entry: Entry, _ width: Int32) -> NSString {
        "\(entry.id) \(entry.lastModified) \(width)" as NSString
    }
}

private final class Keychain: NSObject, Vault {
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
