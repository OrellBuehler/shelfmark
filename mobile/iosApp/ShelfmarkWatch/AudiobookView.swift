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
            let sign = Sign(state: model.state(of: entry))
            List {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 8) {
                        CoverView(entry: entry, width: 240).frame(width: 44, height: 44)
                        VStack(alignment: .leading) {
                            Text(entry.title).font(.headline).lineLimit(3)
                            Text(entry.byline).font(.caption2).foregroundStyle(.secondary).lineLimit(2)
                        }
                    }
                    Label(sign.text, systemImage: sign.image)
                        .font(.caption2)
                        .labelStyle(TightLabelStyle())
                        .foregroundStyle(sign.isStrong ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                        .lineLimit(1)
                }
                .listRowBackground(Color.clear)
                Button {
                    model.catalog.player.open(entry: entry, at: nil)
                    onPlay()
                } label: {
                    Label {
                        VStack(alignment: .leading) {
                            Text(heard(entry) ? "Listen on" : "Listen")
                            Text(model.facts(entry)).font(.caption2).opacity(0.8)
                        }
                    } icon: {
                        Image(systemName: "play.fill")
                    }
                    .foregroundStyle(Color(argb: palette.onAccent))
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
                    Text("Until it is downloaded, it only plays with a connection to your server.")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .listRowBackground(Color.clear)
                }
                if let readers = entry.audio?.narrators, !readers.isEmpty {
                    Text("Read by \(readers.joined(separator: ", "))")
                        .font(.caption2)
                        .foregroundStyle(.secondary)
                        .listRowBackground(Color.clear)
                }
            }
            .tint(Color(argb: palette.accent))
            .alert("There is not enough free space on your watch.", isPresented: $isFull) {}
        }
    }

    private func heard(_ entry: Entry) -> Bool {
        entry.audiobookId.flatMap { model.heard[$0] }.map { $0.position > 0 } ?? false
    }

    private func download(_ entry: Entry) {
        if model.catalog.hasRoom(entry: entry) {
            model.catalog.downloadAudio(entry: entry)
        } else {
            isFull = true
        }
    }
}
