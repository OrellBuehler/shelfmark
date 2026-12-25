import Shared
import SwiftUI

struct DownloadsView: View {
    @EnvironmentObject private var model: Model
    @State private var clears: Fact?

    var body: some View {
        let catalog = model.catalog
        SettingsList(title: "Downloads") {
            Section {
                Toggle(isOn: Binding(get: { model.offline.on }, set: { catalog.setOffline(on: $0) })) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Keep my next books ready")
                        Small("The books you are reading and the next volume of their series are downloaded on Wi-Fi. They are removed a day after you finish them.")
                    }
                }
            }
            Section(model.saved.isEmpty ? "No downloads" : "\(size(model.saved.reduce(0) { $0 + $1.size })) on this phone") {
                ForEach(model.saved, id: \.id) { saved in
                    HStack(spacing: 12) {
                        CoverView(entry: saved.entry, titled: false).frame(width: 36)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(saved.entry.title).lineLimit(1)
                            Small(saved.listens ? "Audiobook · \(size(saved.size))" : size(saved.size))
                        }
                        .frame(maxWidth: .infinity, alignment: .leading)
                        Button("Remove download of \(saved.entry.title)", systemImage: "xmark") { Task { try? await catalog.remove(saved: saved) } }
                            .labelStyle(.iconOnly)
                            .buttonStyle(.borderless)
                    }
                }
                if !model.saved.isEmpty {
                    Button("Remove all downloads", role: .destructive) {
                        clears = Fact(name: "Remove all downloads", value: "Your books stay in your library, and your place in them is kept.")
                    }
                }
            }
        }
        .asks($clears, "Remove", { $0 }) { _ in Task { try? await catalog.removeDownloads() } }
    }

    private func size(_ bytes: Int64) -> String {
        bytes.formatted(.byteCount(style: .file))
    }
}
