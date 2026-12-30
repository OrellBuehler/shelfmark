import Combine
import Network
import Security
import Shared
import UIKit

@MainActor
final class Model: ObservableObject {
    static let shared = Model()
    @Published private(set) var account: Account?
    @Published private(set) var serverVersion: String?
    @Published private(set) var books: [Entry]?
    @Published private(set) var choices: [Choice] = []
    @Published private(set) var filter: Filter
    @Published private(set) var problem: Problem?
    @Published private(set) var spots: [KotlinLong: Spot] = [:]
    @Published private(set) var marks: [KotlinLong: [Marking]] = [:]
    @Published private(set) var highlights: [Marked] = []
    @Published private(set) var remembered: Marking?
    @Published private(set) var words: [Vocable] = []
    @Published private(set) var stats: Stats?
    @Published private(set) var downloads: [KotlinLong: KotlinFloat] = [:]
    @Published private(set) var ideas: [Idea]?
    @Published private(set) var wishes: [Tip] = []
    @Published private(set) var hits: Hits?
    @Published private(set) var passages: Passages?
    @Published private(set) var countries: [Country] = []
    @Published private(set) var country = ""
    @Published private(set) var readers: [EReader]?
    @Published private(set) var parcels: [Parcel] = []
    @Published private(set) var folder: Folder?
    @Published private(set) var heard: [KotlinLong: Heard] = [:]
    @Published private(set) var started: [Started] = []
    @Published private(set) var lanes: [Lined] = []
    @Published private(set) var isList = false
    @Published private(set) var appearance: Appearance
    @Published private(set) var reader: ReaderSettings
    @Published private(set) var offline: Offline
    @Published private(set) var reminder: DailyReminder
    @Published private(set) var saved: [Saved] = []
    @Published private(set) var hasAudio = false
    @Published private(set) var imports: [Import] = []
    @Published var refusesFiles = false
    @Published var cannotOpen = false
    @Published var resumes: Int64?
    var isReading = false
    @Published var search = ""
    let catalog: Catalog
    let library: Library
    let speaker: PhoneSpeaker
    let server: ServerModel
    private let covers = NSCache<NSString, UIImage>()

    init() {
        var folder = URL.applicationSupportDirectory.appending(path: "Books")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        let network = NWPathMonitor()
        network.start(queue: .main)
        let catalog = IosKt.openCatalog(
            vault: Keychain(),
            books: folder.path,
            covers: URL.cachesDirectory.appending(path: "Covers").path,
            unmetered: {
                let path = network.currentPath
                return KotlinBoolean(bool: path.status == .satisfied && !path.isExpensive && !path.isConstrained)
            }
        )
        self.catalog = catalog
        library = Library(folder: folder)
        speaker = PhoneSpeaker(player: catalog.player)
        server = ServerModel(catalog: catalog)
        filter = catalog.filter.value
        appearance = catalog.appearance.value
        reader = catalog.reader.value
        offline = catalog.offline.value
        reminder = catalog.reminder.value
        account = catalog.account.value
        covers.countLimit = 200
        Task { for await account in catalog.account { self.account = account } }
        Task { for await version in catalog.serverVersion { self.serverVersion = version } }
        Task { for await books in catalog.shown { self.books = books } }
        Task { for await choices in catalog.choices { self.choices = choices } }
        Task { for await filter in catalog.filter { self.filter = filter } }
        Task { for await problem in catalog.problem { self.problem = problem } }
        Task { for await spots in catalog.spots { self.spots = spots } }
        Task { for await marks in catalog.marks { self.marks = marks } }
        Task { for await highlights in catalog.highlights { self.highlights = highlights } }
        Task { for await remembered in catalog.remembered { self.remembered = remembered } }
        Task { for await words in catalog.words { self.words = words } }
        Task { for await stats in catalog.stats { self.stats = stats } }
        Task { for await downloads in catalog.downloads { self.downloads = downloads } }
        Task { for await ideas in catalog.discover.ideas { self.ideas = ideas } }
        Task { for await wishes in catalog.discover.wishes { self.wishes = wishes } }
        Task { for await hits in catalog.discover.found { self.hits = hits } }
        Task { for await passages in catalog.inside.found { self.passages = passages } }
        Task { for await countries in catalog.discover.countries { self.countries = countries } }
        Task { for await country in catalog.discover.country { self.country = country } }
        Task { for await readers in catalog.devices.readers { self.readers = readers } }
        Task { for await parcels in catalog.devices.parcels { self.parcels = parcels } }
        Task { for await folder in catalog.devices.folder { self.folder = folder } }
        Task { for await heard in catalog.heard { self.heard = heard } }
        Task { for await started in catalog.started { self.started = started } }
        Task { for await lanes in catalog.lanes { self.lanes = lanes } }
        Task { for await isList in catalog.isList { self.isList = isList.boolValue } }
        Task { for await appearance in catalog.appearance { self.appearance = appearance } }
        Task { for await reader in catalog.reader { self.reader = reader } }
        Task {
            for await reminder in catalog.reminder {
                self.reminder = reminder
                await schedule()
            }
        }
        Task { for await offline in catalog.offline { self.offline = offline } }
        Task { for await saved in catalog.saved { self.saved = saved } }
        Task { for await imports in catalog.imports.all { self.imports = imports } }
        Task { for await hasAudio in catalog.hasAudio { self.hasAudio = hasAudio.boolValue } }
        Task { await followGlimpses() }
    }

    func show(search: String? = nil, order: Order? = nil, downloaded: Bool? = nil, scope: Scope? = nil) {
        let filter = catalog.filter.value
        catalog.show(filter: Filter(
            search: search ?? filter.search,
            order: order ?? filter.order,
            downloaded: downloaded ?? filter.downloaded,
            pick: nil,
            scope: scope ?? filter.scope,
            status: filter.status
        ))
    }

    func show(status: Status?) {
        let filter = catalog.filter.value
        catalog.show(filter: Filter(
            search: filter.search,
            order: filter.order,
            downloaded: filter.downloaded,
            pick: nil,
            scope: filter.scope,
            status: status
        ))
    }

    func show(_ lane: Lane) {
        search = ""
        catalog.show(lane: lane)
    }

    func refresh() async {
        if account?.signedIn == true { _ = try? await catalog.refresh() }
    }

    func add(_ files: [URL]) {
        guard account?.isAdmin == true else {
            refusesFiles = true
            return
        }
        Task {
            var uploads: [Upload] = []
            for file in files { uploads.append(await upload(file)) }
            catalog.imports.add(files: uploads)
        }
    }

    func progress(of id: Int64) -> Double? {
        downloads[KotlinLong(value: id)]?.doubleValue
    }

    func open(_ entry: Entry, at: Quote? = nil, dark: Bool) async -> OpenBook? {
        var file = entry.file
        if file == nil { file = try? await catalog.download(entry: entry) }
        guard let file else { return nil }
        let book = await library.open(
            Book(id: entry.id, title: entry.title, path: file),
            place: spots[KotlinLong(value: entry.id)]?.place,
            at: at,
            look: reader.look.shown(dark: dark, minute: .minuteOfDay)
        )
        cannotOpen = book == nil
        return book
    }

    func ready(_ key: String) -> UIImage? {
        covers.object(forKey: key as NSString)
    }

    func cover(_ entry: Entry, width: Int32) async -> UIImage? {
        let name = key(entry, width)
        if let found = ready(name) { return found }
        guard let path = try? await catalog.cover(entry: entry, width: width) else { return nil }
        return await keep(UIImage(contentsOfFile: path), name)
    }

    func picture(_ address: String?) async -> UIImage? {
        guard let address, let url = URL(string: address) else { return nil }
        if let found = ready(address) { return found }
        guard let (data, _) = try? await URLSession.shared.data(from: url) else { return nil }
        return await keep(UIImage(data: data), address)
    }

    func key(_ entry: Entry, _ width: Int32) -> String {
        "\(entry.id) \(entry.lastModified) \(width)"
    }

    private func keep(_ image: UIImage?, _ key: String) async -> UIImage? {
        guard let image, image.size.width > 1, let ready = await image.byPreparingForDisplay() else { return nil }
        covers.setObject(ready, forKey: key as NSString)
        return ready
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
