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
    @State private var books: [Entry]?
    @State private var search = ""

    var body: some View {
        NavigationStack(path: $path) {
            List {
                if !isAway { note }
                if let books {
                    sections(books)
                } else if trouble == nil {
                    ProgressView().frame(maxWidth: .infinity).listRowBackground(Color.clear)
                }
            }
            .tint(Color(argb: palette.accent))
            .navigationTitle("Audiobooks")
            .searchable(text: $search)
            .task(id: search) { for await found in model.catalog.audiobooks(search: search) { books = found } }
            .refreshable { await model.refresh() }
            .navigationDestination(for: Screen.self) { screen in
                switch screen {
                case let .book(id): AudiobookView(id: id) { path.append(.player) }
                case .player: PlayerView()
                }
            }
        }
    }

    private var isAway: Bool { books != nil && model.account?.signedIn != false && model.problem == .unreachable }

    @ViewBuilder private var note: some View {
        if let trouble { hint(trouble) }
    }

    private var trouble: String? {
        if model.account?.signedIn == false { return "Open Shelfmark on your iPhone to sign in again." }
        switch model.problem {
        case nil: return nil
        case .unreachable: return "Your server can't be reached. What is downloaded still plays."
        case .outdated: return "Your server is too old for this app. Update the server."
        default: return "The server reported an error."
        }
    }

    private func hint(_ text: String) -> some View {
        Text(text).font(.footnote).foregroundStyle(.secondary).listRowBackground(Color.clear)
    }

    @ViewBuilder private func sections(_ books: [Entry]) -> some View {
        let coming = books.filter { model.state(of: $0) == .waiting || model.state(of: $0) == .coming }
        let saved = books.filter { model.state(of: $0) == .there }
        let others = books.filter { model.state(of: $0) == nil || model.state(of: $0) == .failed }
        if search.isEmpty, let now = speaker.playing {
            NavigationLink(value: Screen.player) {
                BookRow(entry: now.entry, facts: now.plays ? "Playing" : "Paused", sign: Sign(image: "waveform"))
            }
        }
        if !coming.isEmpty { Section("Downloading") { rows(coming) } }
        if !saved.isEmpty { Section("Downloaded") { rows(saved) } }
        if saved.isEmpty, coming.isEmpty, search.isEmpty, !books.isEmpty {
            hint("Nothing is downloaded yet. Downloads play without your iPhone. You can also choose them on the iPhone.")
        }
        if isAway { note }
        if !others.isEmpty { Section("Not downloaded") { rows(others).opacity(isAway ? 0.5 : 1) } }
        if books.isEmpty { hint(search.isEmpty ? "There are no audiobooks on your server yet." : "No audiobook found.") }
    }

    private func rows(_ books: [Entry]) -> some View {
        ForEach(books, id: \.id) { entry in
            NavigationLink(value: Screen.book(entry.id)) {
                BookRow(entry: entry, facts: facts(entry), sign: Sign(state: model.state(of: entry)))
            }
        }
    }

    private func facts(_ entry: Entry) -> String {
        switch model.state(of: entry) {
        case .waiting: "Waits for a connection"
        case .coming: (model.progress(of: entry) ?? 0).formatted(.percent.precision(.fractionLength(0)))
        case .failed: "Download failed"
        default: model.facts(entry)
        }
    }
}

struct Sign {
    let image: String
    var text = ""
    var isStrong = true

    init(image: String) { self.image = image }

    init(state: OnWatch?) {
        switch state {
        case .there: (image, text) = ("checkmark.circle.fill", "Downloaded")
        case .waiting: (image, text, isStrong) = ("clock", "Waiting", false)
        case .coming: (image, text) = ("arrow.down.circle.dotted", "Downloading")
        case .failed: (image, text, isStrong) = ("exclamationmark.triangle", "Not downloaded", false)
        default: (image, text, isStrong) = ("icloud.and.arrow.down", "Not downloaded", false)
        }
    }
}

struct TightLabelStyle: LabelStyle {
    func makeBody(configuration: Configuration) -> some View {
        HStack(spacing: 4) {
            configuration.icon
            configuration.title
        }
    }
}

private struct BookRow: View {
    let entry: Entry
    let facts: String
    let sign: Sign

    var body: some View {
        HStack(spacing: 8) {
            CoverView(entry: entry, width: 240).frame(width: 36, height: 36)
            VStack(alignment: .leading, spacing: 1) {
                Text(entry.title).font(.system(.body, design: .rounded)).lineLimit(2)
                HStack(spacing: 4) {
                    Image(systemName: sign.image)
                        .foregroundStyle(sign.isStrong ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                        .accessibilityLabel(sign.text)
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
