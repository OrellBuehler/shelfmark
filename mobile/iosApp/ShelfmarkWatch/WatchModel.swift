import Combine
import Shared
import UIKit
import WatchConnectivity
import WatchKit

@MainActor
final class WatchModel: NSObject, ObservableObject {
    @Published private(set) var account: Account?
    @Published private(set) var downloads: [KotlinLong: KotlinFloat] = [:]
    @Published private(set) var carried: Carried?
    @Published private(set) var heard: [KotlinLong: Heard] = [:]
    @Published private(set) var appearance: Appearance
    @Published private(set) var problem: Problem?
    let catalog: Catalog
    let speaker: PhoneSpeaker
    private let covers = NSCache<NSString, UIImage>()
    private var refreshed = Date.distantPast
    private var news: String?
    private var taking: Task<Void, Never>?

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
        Task { for await account in catalog.account { self.account = account } }
        Task { for await downloads in catalog.downloads { self.downloads = downloads } }
        Task { for await carried in catalog.carried { self.carried = carried } }
        Task { for await heard in catalog.heard { self.heard = heard } }
        Task { for await appearance in catalog.appearance { self.appearance = appearance } }
        Task { for await problem in catalog.problem { self.problem = problem } }
        #if DEBUG
            if let account = ProcessInfo.processInfo.environment["ACCOUNT"] {
                take(account, ProcessInfo.processInfo.environment["ORDERS"])
                return
            }
        #endif
        WCSession.default.delegate = self
        WCSession.default.activate()
        Task {
            for await news in catalog.news {
                self.news = news
                tell()
            }
        }
    }

    func refresh() async {
        guard account?.signedIn == true else { return }
        refreshed = .now
        _ = try? await catalog.refresh()
    }

    func wake() async {
        if -refreshed.timeIntervalSinceNow > 300 {
            await refresh()
        } else {
            try? await catalog.resumeDownloads()
            if catalog.hasUnsent() { try? await catalog.sync() }
        }
    }

    func receive() async {
        NSLog("SHELF background task")
        defer { NSLog("SHELF background task ends") }
        let session = WCSession.default
        for _ in 0 ..< 25 {
            try? await Task.sleep(for: .milliseconds(200))
            if session.activationState == .activated, !session.hasContentPending { break }
        }
        await taking?.value
        await settleDownloads()
    }

    func settleDownloads() async {
        try? await catalog.settleDownloads()
    }

    func send() async {
        try? await catalog.sync()
        try? await catalog.resumeDownloads()
        await settleDownloads()
        sendLater()
    }

    func sendLater() {
        guard speaker.playing?.plays == true || catalog.hasUnsent() || catalog.hasWaitingDownloads() else { return }
        WKApplication.shared().scheduleBackgroundRefresh(withPreferredDate: Date.now + 20 * 60, userInfo: nil) { _ in }
    }

    func state(of entry: Entry) -> OnWatch? {
        carried?.state(entry: entry)
    }

    func progress(of entry: Entry) -> Double? {
        downloads[KotlinLong(value: entry.audioKey)]?.doubleValue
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

    private func take(_ account: String?, _ orders: String?) {
        let before = taking
        taking = Task {
            NSLog("SHELF take waits \(before != nil)")
            await before?.value
            NSLog("SHELF take starts")
            if let account { try? await catalog.follow(handover: account) }
            NSLog("SHELF followed")
            if let orders { try? await catalog.carry(letter: orders) }
            NSLog("SHELF carried \(orders ?? "-")")
        }
    }

    private func tell() {
        let session = WCSession.default
        NSLog("SHELF tell \(news ?? "-")")
        guard session.activationState == .activated else { return }
        if let news { try? session.updateApplicationContext(["news": news]) }
        if session.isReachable { session.sendMessage(news.map { ["news": $0] } ?? ["asks": "account"], replyHandler: take) }
    }
}

extension WatchModel: WCSessionDelegate {
    nonisolated func session(_ session: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: (any Error)?) {
        take(session.receivedApplicationContext)
        Task { @MainActor in tell() }
    }

    nonisolated func sessionReachabilityDidChange(_: WCSession) {
        Task { @MainActor in tell() }
    }

    nonisolated func session(_: WCSession, didReceiveMessage message: [String: Any]) {
        take(message)
    }

    nonisolated func session(_: WCSession, didReceiveApplicationContext context: [String: Any]) {
        take(context)
    }

    private nonisolated func take(_ context: [String: Any]) {
        let account = context["account"] as? String
        let orders = context["orders"] as? String
        NSLog("SHELF got \(orders ?? "-")")
        Task { @MainActor in take(account, orders) }
    }
}
