import Combine
import Shared
import UIKit
import WatchConnectivity
import WatchKit

@MainActor
final class WatchModel: NSObject, ObservableObject {
    @Published private(set) var account: Account?
    @Published private(set) var books: [Entry]?
    @Published private(set) var started: [Started] = []
    @Published private(set) var downloads: [KotlinLong: KotlinFloat] = [:]
    @Published private(set) var heard: [KotlinLong: Heard] = [:]
    @Published private(set) var appearance: Appearance
    @Published private(set) var problem: Problem?
    let catalog: Catalog
    let speaker: PhoneSpeaker
    private let covers = NSCache<NSString, UIImage>()
    private var refreshed = Date.distantPast

    override init() {
        var folder = URL.applicationSupportDirectory.appending(path: "Books")
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try? folder.setResourceValues(values)
        let catalog = WatchKt.openCatalog(vault: Keychain(), books: folder.path, covers: URL.cachesDirectory.appending(path: "Covers").path)
        self.catalog = catalog
        speaker = PhoneSpeaker(player: catalog.player)
        account = catalog.account.value
        appearance = catalog.appearance.value
        super.init()
        covers.countLimit = 60
        Task {
            for await account in catalog.account {
                self.account = account
                show(search: "")
            }
        }
        Task { for await books in catalog.shown { self.books = books?.filter(\.playable) } }
        Task { for await started in catalog.started { self.started = started.filter(\.listens) } }
        Task { for await downloads in catalog.downloads { self.downloads = downloads } }
        Task { for await heard in catalog.heard { self.heard = heard } }
        Task { for await appearance in catalog.appearance { self.appearance = appearance } }
        Task { for await problem in catalog.problem { self.problem = problem } }
        #if DEBUG
            if let account = ProcessInfo.processInfo.environment["ACCOUNT"] {
                follow(account)
                return
            }
        #endif
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    func show(search: String) {
        catalog.show(filter: Filter(search: search, order: .added, downloaded: false, pick: nil, scope: .audiobooks, status: nil))
    }

    func refresh() async {
        guard account?.signedIn == true else { return }
        refreshed = .now
        _ = try? await catalog.refresh()
    }

    func wake() async {
        if -refreshed.timeIntervalSinceNow > 300 {
            await refresh()
        } else if catalog.hasUnsent() {
            try? await catalog.sync()
        }
    }

    func settleDownloads() async {
        try? await catalog.settleDownloads()
    }

    func send() async {
        try? await catalog.sync()
        sendLater()
    }

    func sendLater() {
        guard speaker.playing?.plays == true || catalog.hasUnsent() else { return }
        WKApplication.shared().scheduleBackgroundRefresh(withPreferredDate: Date.now + 20 * 60, userInfo: nil) { _ in }
    }

    func progress(of entry: Entry) -> Double? {
        downloads[KotlinLong(value: entry.audioKey)]?.doubleValue
    }

    func hasRoom(for entry: Entry) -> Bool {
        let disk = try? FileManager.default.attributesOfFileSystem(forPath: NSHomeDirectory())
        let free = (disk?[.systemFreeSize] as? NSNumber)?.int64Value ?? .max
        return free - (entry.audio?.size ?? 0) > 200_000_000
    }

    func facts(_ entry: Entry) -> String {
        let length = entry.audio?.durationMs ?? 0
        guard let heard = entry.audiobookId.flatMap({ heard[$0] }), heard.position > 0, heard.position < length else {
            return StatsKt.duration(seconds: length / 1000)
        }
        return "\(StatsKt.duration(seconds: (length - heard.position) / 1000)) left"
    }

    func cover(_ entry: Entry, width: Int32) async -> UIImage? {
        let name = "\(entry.id) \(entry.lastModified) \(width)" as NSString
        if let found = covers.object(forKey: name) { return found }
        guard let path = try? await catalog.cover(entry: entry, width: width), let image = UIImage(contentsOfFile: path) else { return nil }
        covers.setObject(image, forKey: name)
        return image
    }

    private func follow(_ account: String?) {
        guard let account else { return }
        Task { try? await catalog.follow(handover: account) }
    }
}

extension WatchModel: WCSessionDelegate {
    nonisolated func session(_ session: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: (any Error)?) {
        take(session.receivedApplicationContext)
        ask(session)
    }

    nonisolated func sessionReachabilityDidChange(_ session: WCSession) {
        ask(session)
    }

    nonisolated func session(_: WCSession, didReceiveApplicationContext context: [String: Any]) {
        take(context)
    }

    private nonisolated func ask(_ session: WCSession) {
        guard session.receivedApplicationContext.isEmpty, session.isReachable else { return }
        session.sendMessage(["asks": "account"], replyHandler: take)
    }

    private nonisolated func take(_ context: [String: Any]) {
        let account = context["account"] as? String
        Task { @MainActor in follow(account) }
    }
}
