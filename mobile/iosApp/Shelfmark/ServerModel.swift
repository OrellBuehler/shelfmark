import Combine
import Shared

@MainActor
final class ServerModel: ObservableObject {
    struct Doing {
        var stage: Stage?
        var outcome: String?
    }

    @Published private(set) var folders: [AudioFolder]?
    @Published private(set) var issues = 0
    @Published private(set) var directory: Directory?
    @Published private(set) var members: [Member]?
    @Published private(set) var logins: [Login]?
    @Published private(set) var scanning = Doing()

    init(catalog: Catalog) {
        let folders = catalog.audioFolders
        Task { for await all in folders.all { self.folders = all } }
        Task { for await issues in folders.issues { self.issues = issues.intValue } }
        Task { for await directory in folders.directory { self.directory = directory } }
        Task { for await members in catalog.people.members { self.members = members } }
        Task { for await logins in catalog.people.logins { self.logins = logins } }
        follow(folders.scanning, \.scanning)
    }

    private func follow(_ errand: Errand, _ path: ReferenceWritableKeyPath<ServerModel, Doing>) {
        Task { for await stage in errand.stage { self[keyPath: path].stage = stage } }
        Task { for await outcome in errand.outcome { self[keyPath: path].outcome = outcome } }
    }
}
