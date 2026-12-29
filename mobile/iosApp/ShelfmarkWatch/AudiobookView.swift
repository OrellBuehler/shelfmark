import Shared
import SwiftUI

struct AudiobookView: View {
    let id: Int64
    let onPlay: () -> Void
    @EnvironmentObject private var model: WatchModel
    @EnvironmentObject private var speaker: PhoneSpeaker
    @Environment(\.palette) private var palette
    @State private var isFull = false

    var body: some View {
        if let entry = model.catalog.find(id: id) {
            let progress = model.progress(of: entry)
            List {
                VStack(spacing: 4) {
                    CoverView(entry: entry, width: 480).frame(height: 84)
                    Text(entry.title).font(.headline)
                    Text(entry.byline).font(.footnote)
                    Text(facts(entry)).font(.caption2).foregroundStyle(.secondary)
                }
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity)
                .listRowBackground(Color.clear)
                Button(heard(entry) ? "Listen on" : "Listen", systemImage: "play.fill") {
                    model.catalog.player.open(entry: entry, at: nil)
                    onPlay()
                }
                .listItemTint(Color(argb: palette.accent))
                if let progress {
                    Section {
                        ProgressView(value: progress) { Text("Downloading") }
                        Button("Cancel", systemImage: "xmark") { model.catalog.cancelDownload(id: entry.audioKey) }
                    } footer: {
                        Text("This goes on when you lower your wrist. It is fastest on the charger, near your Wi-Fi.")
                    }
                } else if entry.audioSaved {
                    Button("Remove from watch", systemImage: "trash", role: .destructive) {
                        Task { try? await model.catalog.removeAudio(entry: entry) }
                    }
                } else {
                    Button { download(entry) } label: {
                        Label {
                            VStack(alignment: .leading) {
                                Text("Download")
                                Text((entry.audio?.size ?? 0).formatted(.byteCount(style: .file))).font(.caption2).foregroundStyle(.secondary)
                            }
                        } icon: {
                            Image(systemName: "arrow.down.circle")
                        }
                    }
                }
            }
            .alert("There is not enough free space on your watch.", isPresented: $isFull) {}
        }
    }

    private func heard(_ entry: Entry) -> Bool {
        entry.audiobookId.flatMap { model.heard[$0] }.map { $0.position > 0 } ?? false
    }

    private func facts(_ entry: Entry) -> String {
        let narrators = entry.audio?.narrators.joined(separator: ", ") ?? ""
        return [narrators.isEmpty ? nil : "Read by \(narrators)", model.facts(entry)].compactMap { $0 }.joined(separator: " · ")
    }

    private func download(_ entry: Entry) {
        if model.hasRoom(for: entry) {
            model.catalog.downloadAudio(entry: entry)
        } else {
            isFull = true
        }
    }
}
