import Shared
import SwiftUI

struct WatchView: View {
    @EnvironmentObject private var model: Model
    @State private var books: [Entry] = []
    @State private var search = ""

    var body: some View {
        let ready = books.filter { [.there, .leaving].contains(model.carried.state(entry: $0)) }
        let unready = books.filter { [.waiting, .coming, .failed].contains(model.carried.state(entry: $0)) }
        let others = books.filter { model.carried.state(entry: $0) == nil }
        SettingsList(title: "Apple Watch") {
            if model.watch == .bare {
                Section { Text("Shelfmark is not on your watch yet. Open the Watch app on this iPhone and install it there.") }
            }
            if !ready.isEmpty || (search.isEmpty && unready.isEmpty) {
                Section("On your watch") {
                    if ready.isEmpty { Small("No audiobooks yet. Add the ones you want to hear without your iPhone.") }
                    rows(ready)
                }
            }
            if !unready.isEmpty {
                Section {
                    rows(unready)
                } header: {
                    Text("Not ready yet")
                } footer: {
                    Small("The watch downloads them by itself when it wakes up near your iPhone. Open Shelfmark on the watch to start right away. It is fastest on the charger, near your Wi-Fi.")
                }
            }
            if !others.isEmpty { Section("Not on your watch") { rows(others) } }
        }
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search audiobooks")
        .autocorrectionDisabled()
        .task(id: search) { for await found in model.catalog.audiobooks(search: search) { books = found } }
    }

    private func rows(_ books: [Entry]) -> some View {
        ForEach(books, id: \.id) { entry in
            HStack(spacing: 12) {
                CoverView(entry: entry, titled: false).frame(width: 40)
                VStack(alignment: .leading, spacing: 2) {
                    Text(entry.title).lineLimit(1)
                    WatchFacts(entry: entry)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                WatchButtons(entry: entry)
            }
        }
    }
}

struct WatchFacts: View {
    let entry: Entry
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette

    var body: some View {
        let state = model.carried.state(entry: entry)
        let length = StatsKt.duration(seconds: (entry.audio?.durationMs ?? 0) / 1000)
        let size = (entry.audio?.size ?? 0).formatted(.byteCount(style: .file))
        HStack(alignment: .firstTextBaseline, spacing: 4) {
            if let state {
                Image(systemName: state.image)
                    .foregroundStyle(state == .failed ? .orange : Color(argb: state == .there ? palette.accent : palette.muted))
                    .accessibilityHidden(true)
                Text(state.text)
            } else {
                Text("\(length) · \(size)")
            }
        }
        .font(.footnote)
        .foregroundStyle(Color(argb: palette.muted))
    }
}

struct WatchButtons: View {
    let entry: Entry
    @EnvironmentObject private var model: Model

    var body: some View {
        let state = model.carried.state(entry: entry)
        HStack(spacing: 16) {
            switch state {
            case nil: bring("Add \(entry.title) to your watch", "plus.circle")
            case .failed: bring("Try \(entry.title) again", "arrow.clockwise")
            case .leaving: bring("Keep \(entry.title) on your watch", "arrow.uturn.backward")
            default: EmptyView()
            }
            if state != nil, state != .leaving {
                Button("Remove \(entry.title) from your watch", systemImage: "xmark") { model.catalog.watch.remove(entry: entry) }
            }
        }
        .font(.title3)
        .labelStyle(.iconOnly)
        .buttonStyle(.borderless)
    }

    private func bring(_ name: String, _ image: String) -> some View {
        Button(name, systemImage: image) { model.catalog.watch.bring(entry: entry) }
    }
}

private extension OnWatch {
    var image: String {
        switch self {
        case .waiting: "clock"
        case .coming: "arrow.down.circle"
        case .there: "checkmark.circle.fill"
        case .leaving: "minus.circle"
        case .failed: "exclamationmark.triangle"
        }
    }
}
