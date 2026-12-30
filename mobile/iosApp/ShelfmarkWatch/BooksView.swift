import Shared
import SwiftUI

enum Screen: Hashable {
    case book(Int64)
    case player
}

struct BooksView: View {
    @EnvironmentObject private var model: WatchModel
    @EnvironmentObject private var speaker: PhoneSpeaker
    @Environment(\.palette) private var palette
    @State private var path: [Screen] = []
    @State private var search = ""

    var body: some View {
        NavigationStack(path: $path) {
            List {
                if !isAway { note }
                if let books = model.books {
                    sections(books)
                } else if trouble == nil {
                    ProgressView().frame(maxWidth: .infinity).listRowBackground(Color.clear)
                }
            }
            .tint(Color(argb: palette.accent))
            .navigationTitle("Audiobooks")
            .searchable(text: $search)
            .onChange(of: search) { _, search in model.show(search: search) }
            .refreshable { await model.refresh() }
            .navigationDestination(for: Screen.self) { screen in
                switch screen {
                case let .book(id): AudiobookView(id: id) { path.append(.player) }
                case .player: PlayerView()
                }
            }
        }
    }

    private var isAway: Bool { model.books != nil && model.account?.signedIn != false && model.problem == .unreachable }

    @ViewBuilder private var note: some View {
        if let trouble { Text(trouble).font(.footnote).foregroundStyle(.secondary).listRowBackground(Color.clear) }
    }

    private var trouble: String? {
        if model.account?.signedIn == false { return "Open Shelfmark on your iPhone to sign in again." }
        switch model.problem {
        case nil: return nil
        case .unreachable: return "Your server can't be reached."
        case .outdated: return "Your server is too old for this app. Update the server."
        default: return "The server reported an error."
        }
    }

    @ViewBuilder private func sections(_ books: [Entry]) -> some View {
        if search.isEmpty {
            if let now = speaker.playing {
                NavigationLink(value: Screen.player) {
                    BookRow(entry: now.entry, facts: now.plays ? "Playing" : "Paused", sign: "waveform")
                }
            }
            let started = model.started.map(\.entry).filter { $0.id != speaker.playing?.entry.id }.prefix(3)
            if !started.isEmpty { Section("Continue") { rows(Array(started)) } }
            let saved = books.filter { $0.audioSaved || model.progress(of: $0) != nil }
            if !saved.isEmpty { Section("On this watch") { rows(saved) } }
        }
        if isAway { note }
        Section(search.isEmpty ? "All audiobooks" : "Found") {
            if books.isEmpty { Text(search.isEmpty ? "There are no audiobooks on your server yet." : "No audiobook found.").foregroundStyle(.secondary) }
            rows(books)
        }
    }

    private func rows(_ books: [Entry]) -> some View {
        ForEach(books, id: \.id) { entry in
            NavigationLink(value: Screen.book(entry.id)) {
                BookRow(entry: entry, facts: facts(entry), sign: entry.audioSaved ? "checkmark.circle.fill" : nil)
            }
        }
    }

    private func facts(_ entry: Entry) -> String {
        if let progress = model.progress(of: entry) { return "Downloading, \(progress.formatted(.percent.precision(.fractionLength(0))))" }
        return model.facts(entry)
    }
}

private struct BookRow: View {
    let entry: Entry
    let facts: String
    let sign: String?

    var body: some View {
        HStack(spacing: 8) {
            CoverView(entry: entry, width: 240).frame(width: 36, height: 36)
            VStack(alignment: .leading, spacing: 1) {
                Text(entry.title).font(.system(.body, design: .rounded)).lineLimit(2)
                HStack(spacing: 4) {
                    if let sign { Image(systemName: sign).foregroundStyle(.tint) }
                    Text(facts)
                }
                .font(.caption2)
                .foregroundStyle(.secondary)
                .lineLimit(1)
            }
        }
    }
}

struct CoverView: View {
    let entry: Entry
    let width: Int32
    @EnvironmentObject private var model: WatchModel
    @State private var image: UIImage?

    var body: some View {
        Group {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
            } else {
                Color(argb: entry.paint)
                    .aspectRatio(1, contentMode: .fit)
                    .overlay { Image(systemName: "headphones").foregroundStyle(.white.opacity(0.8)) }
            }
        }
        .clipShape(.rect(cornerRadius: 5))
        .accessibilityHidden(true)
        .task(id: entry.lastModified) {
            if entry.pictured { image = await model.cover(entry, width: width) }
        }
    }
}
