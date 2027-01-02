import Combine
import WatchConnectivity

@MainActor
final class WatchLink: NSObject, WCSessionDelegate {
    enum Watch { case none, bare, ready }

    @Published private(set) var watch = Watch.none
    private let onNews: (String) -> Void
    private var account: String?
    private var orders = "[]"

    init(onNews: @escaping (String) -> Void) {
        self.onNews = onNews
        super.init()
        #if DEBUG
            if let news = ProcessInfo.processInfo.environment["WATCH"] {
                watch = .ready
                onNews(news)
                return
            }
        #endif
        guard WCSession.isSupported() else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    func follow(_ account: String?) {
        guard account != nil || self.account != nil else { return }
        self.account = account ?? ""
        send()
    }

    func pass(_ orders: String) {
        self.orders = orders
        send()
    }

    private var letter: [String: String] { account.map { ["account": $0, "orders": orders] } ?? [:] }

    private func send() {
        let session = WCSession.default
        guard WCSession.isSupported(), session.activationState == .activated else { return }
        watch = !session.isPaired ? .none : session.isWatchAppInstalled ? .ready : .bare
        guard watch == .ready, !letter.isEmpty else { return }
        try? session.updateApplicationContext(letter)
        if session.isReachable { session.sendMessage(letter, replyHandler: nil) }
        hear(session.receivedApplicationContext)
    }

    private func hear(_ message: [String: Any]) {
        if let news = message["news"] as? String { onNews(news) }
    }

    nonisolated func session(_: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: (any Error)?) {
        Task { @MainActor in send() }
    }

    nonisolated func sessionWatchStateDidChange(_: WCSession) {
        Task { @MainActor in send() }
    }

    nonisolated func session(_: WCSession, didReceiveApplicationContext context: [String: Any]) {
        Task { @MainActor in hear(context) }
    }

    nonisolated func session(_: WCSession, didReceiveMessage message: [String: Any], replyHandler: @escaping ([String: Any]) -> Void) {
        Task { @MainActor in
            hear(message)
            replyHandler(letter)
        }
    }

    nonisolated func sessionDidBecomeInactive(_: WCSession) {}

    nonisolated func sessionDidDeactivate(_ session: WCSession) {
        session.activate()
    }
}
