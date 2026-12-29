import Shared
import SwiftUI

struct HighlightsView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var search = ""
    @State private var editing: MarkRef?
    @State private var open: OpenBook?

    var body: some View {
        let shown = HighlightsKt.matching(model.highlights, search: search)
        List {
            ForEach(shown, id: \.entry.id) { book in
                Section {
                    ForEach(book.marks, id: \.id) { row($0, of: book.entry) }
                } header: {
                    NavigationLink(value: Route.book(book.entry.id)) { header(book.entry) }
                        .buttonStyle(.plain)
                        .textCase(nil)
                }
            }
            .listRowBackground(Color(argb: palette.surface))
        }
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .overlay {
            if shown.isEmpty {
                Text(model.highlights.isEmpty ? "What you highlight and note in your books appears here." : "Nothing found.")
                    .foregroundStyle(Color(argb: palette.muted))
                    .multilineTextAlignment(.center)
                    .padding(32)
            }
        }
        .navigationTitle("Highlights")
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search highlights and notes")
        .autocorrectionDisabled()
        .sheet(item: $editing) { editing in
            if let (entry, mark) = find(editing.id) { MarkView(model: model, entry: entry, mark: mark) }
        }
        .fullScreenCover(item: $open) { OpenBookView(model: model, open: $0) }
    }

    private func header(_ entry: Entry) -> some View {
        HStack(spacing: 12) {
            CoverView(entry: entry, titled: false).frame(width: 32)
            VStack(alignment: .leading, spacing: 2) {
                Text(entry.title).font(.subheadline.weight(.semibold)).foregroundStyle(Color(argb: palette.ink))
                Text(entry.byline).font(.caption).foregroundStyle(Color(argb: palette.muted))
            }
            .lineLimit(1)
            Spacer(minLength: 0)
        }
        .padding(.vertical, 4)
        .contentShape(.rect)
    }

    private func row(_ mark: Marking, of entry: Entry) -> some View {
        HStack(spacing: 12) {
            MarkButton(mark: mark, entry: entry, open: $open) { MarkRow(mark: mark) }
            Button("Edit", systemImage: "pencil") { editing = MarkRef(id: mark.id) }
                .labelStyle(.iconOnly)
                .buttonStyle(.borderless)
                .foregroundStyle(.secondary)
        }
        .swipeActions { Button("Remove", role: .destructive) { model.catalog.remove(mark: mark) } }
    }

    private func find(_ id: String) -> (Entry, Marking)? {
        for book in model.highlights {
            if let mark = book.marks.first(where: { $0.id == id }) { return (book.entry, mark) }
        }
        return nil
    }
}

struct MarkButton<Content: View>: View {
    let mark: Marking
    let entry: Entry
    @Binding var open: OpenBook?
    @ViewBuilder let content: Content
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @State private var opens = false

    var body: some View {
        Button {
            opens = true
            Task {
                open = await model.open(entry, at: mark.quote, dark: scheme == .dark)
                opens = false
            }
        } label: {
            content
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(opens)
    }
}
