import Shared
import SwiftUI

private let few = 3

struct InsideView: View {
    private struct Query: Equatable {
        let text: String
        let tries: Int
    }

    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @Environment(\.palette) private var palette
    @State private var text: String
    @State private var tries = 0
    @State private var whole: Set<Int64> = []
    @State private var opens = false
    @State private var open: OpenBook?
    @State private var signsIn = false

    init(text: String) {
        _text = State(initialValue: text)
    }

    private var words: String { text.trimmingCharacters(in: .whitespaces) }

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 12) { content }
                .multilineTextAlignment(.center)
                .padding([.horizontal, .bottom])
        }
        .id(model.passages?.search)
        .overlay { if model.passages == nil, !words.isEmpty { Loading() } }
        .background(Color(argb: palette.background))
        .navigationTitle("Search inside the books")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $text, placement: .navigationBarDrawer(displayMode: .always), prompt: "A sentence or a few words")
        .autocorrectionDisabled()
        .textInputAutocapitalization(.never)
        .onSubmit(of: .search) { tries += 1 }
        .onChange(of: model.passages?.search) { whole = [] }
        .task(id: Query(text: text, tries: tries)) { try? await model.catalog.inside.search(text: text) }
        .fullScreenCover(item: $open) { OpenBookView(model: model, open: $0) }
        .sheet(isPresented: $signsIn) { SignInView { signsIn = false } }
    }

    @ViewBuilder private var content: some View {
        if words.isEmpty {
            remark("Type a sentence or a few words from the book.")
        } else if let found = model.passages {
            if let problem = found.problem {
                ConnectionNotice(problem: problem) { signsIn = true }.multilineTextAlignment(.leading)
                if model.account?.signedIn == true { Button("Try again") { tries += 1 }.buttonStyle(.bordered) }
            } else {
                results(found)
            }
        }
    }

    @ViewBuilder private func results(_ found: Passages) -> some View {
        if found.left > 0 { Muted(text: "\(count(found.left)) still to be read. More passages can turn up.") }
        if found.closest { Muted(text: "No passage has all of these words. These come closest.") }
        ForEach(found.volumes, id: \.entry.id) { panel($0) }
        if found.more { Muted(text: "There are more passages. Add a word to narrow them down.") }
        if found.volumes.isEmpty {
            if words.count < few {
                remark("Type a sentence or a few words from the book.")
            } else {
                remark("No book has these words in its text.")
                if found.unread > 0 { Muted(text: "\(count(found.unread)) without an EPUB or a PDF with text cannot be searched.") }
            }
        }
    }

    private func panel(_ volume: Volume) -> some View {
        let id = volume.entry.id
        let shown = whole.contains(id) ? volume.passages : Array(volume.passages.prefix(few))
        return VStack(alignment: .leading, spacing: 0) {
            NavigationLink(value: Route.book(id)) {
                BookLine(entry: volume.entry).padding(.horizontal, 16).padding(.top, 16).padding(.bottom, 6)
            }
            ForEach(Array(shown.enumerated()), id: \.offset) { _, passage in row(volume, passage) }
            if shown.count < volume.passages.count {
                Button("Show \(volume.passages.count - shown.count) more") { whole.insert(id) }
                    .font(.subheadline)
                    .foregroundStyle(Color(argb: palette.accent))
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
            }
        }
        .buttonStyle(.plain)
        .multilineTextAlignment(.leading)
        .padding(.bottom, 8)
        .frame(maxWidth: 640)
        .background(Color(argb: palette.surface), in: .rect(cornerRadius: 20))
    }

    @ViewBuilder private func row(_ volume: Volume, _ passage: Passage) -> some View {
        let label = PassageRow(
            chapter: passage.quote.chapter,
            at: passage.page.map { "Page \($0)" }
                ?? passage.quote.place.totalProgression.formatted(.percent.precision(.fractionLength(0))),
            before: passage.before,
            text: passage.text,
            after: passage.after,
            lines: 6,
            ink: Color(argb: palette.ink),
            muted: Color(argb: palette.muted),
            accent: Color(argb: palette.accent)
        )
        .fontDesign(.serif)
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .contentShape(.rect)
        if let entry = model.catalog.find(volume: volume) {
            Button { read(entry, passage) } label: { label }.disabled(opens)
        } else {
            NavigationLink(value: Route.book(volume.entry.id)) { label }
        }
    }

    private func remark(_ text: String) -> some View {
        Text(text)
            .foregroundStyle(Color(argb: palette.muted))
            .padding(.horizontal, 24)
            .padding(.top, 48)
    }

    private func count(_ books: Int32) -> String { books == 1 ? "1 book" : "\(books) books" }

    private func read(_ entry: Entry, _ passage: Passage) {
        opens = true
        Task {
            open = await model.open(entry, at: passage.quote, dark: scheme == .dark)
            opens = false
        }
    }
}
