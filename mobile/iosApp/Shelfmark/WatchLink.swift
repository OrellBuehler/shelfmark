import WatchConnectivity

@MainActor
final class WatchLink: NSObject, WCSessionDelegate {
    private var account: String?

    override init() {
        super.init()
        guard WCSession.isSupported() else { return }
        WCSession.default.delegate = self
        WCSession.default.activate()
    }

    func follow(_ account: String?) {
        guard account != nil || self.account != nil else { return }
        self.account = account ?? ""
        send()
    }

    private func send() {
        let session = WCSession.default
        guard let account, WCSession.isSupported(), session.activationState == .activated, session.isWatchAppInstalled else { return }
        try? session.updateApplicationContext(["account": account])
    }

    nonisolated func session(_: WCSession, activationDidCompleteWith _: WCSessionActivationState, error _: (any Error)?) {
        Task { @MainActor in send() }
    }

    nonisolated func sessionWatchStateDidChange(_: WCSession) {
        Task { @MainActor in send() }
    }

    nonisolated func session(_: WCSession, didReceiveMessage _: [String: Any], replyHandler: @escaping ([String: Any]) -> Void) {
        Task { @MainActor in replyHandler(account.map { ["account": $0] } ?? [:]) }
    }

    nonisolated func sessionDidBecomeInactive(_: WCSession) {}

    nonisolated func sessionDidDeactivate(_ session: WCSession) {
        session.activate()
    }
}
