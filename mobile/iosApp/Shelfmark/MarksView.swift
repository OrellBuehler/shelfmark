import Shared
import SwiftUI

struct Selected {
    let quote: Quote
    let whole: Quote
    let over: [String]
    let isLow: Bool
}

struct MarkRef: Identifiable {
    let id: String
}

struct Word: Identifiable {
    let id: String
}

private struct Inks: View {
    let chosen: Ink?
    let onChoose: (Ink) -> Void

    var body: some View {
        HStack(spacing: 4) {
            ForEach(Ink.allCases, id: \.self) { ink in
                Button { onChoose(ink) } label: {
                    Circle()
                        .fill(Color(argb: ink.color))
                        .frame(width: 30, height: 30)
                        .overlay { if ink == chosen { Image(systemName: "checkmark").fontWeight(.bold).foregroundStyle(.black) } }
                        .frame(width: 48, height: 44)
                        .contentShape(.rect)
                }
                .accessibilityLabel(ink.label)
                .accessibilityAddTraits(ink == chosen ? .isSelected : [])
            }
        }
        .buttonStyle(.borderless)
    }
}

struct SelectionBar: View {
    let text: String
    let entry: Entry?
    @Binding var word: Word?
    @Binding var translation: String?
    let onInk: (Ink) -> Void
    let onNote: () -> Void
    let onShare: () -> Void
    let onLookUp: () -> Void
    let onCopy: () -> Void
    @Environment(\.openURL) private var openURL

    var body: some View {
        VStack(spacing: 4) {
            Inks(chosen: nil, onChoose: onInk)
            HStack(spacing: 20) {
                Button("Note", action: onNote)
                Button("Copy") {
                    UIPasteboard.general.string = text
                    onCopy()
                }
                Button("Share", action: onShare)
                Menu("Look up") {
                    Button("Dictionary") {
                        onLookUp()
                        word = Word(id: text)
                    }
                    Button("Translate") {
                        onLookUp()
                        translation = text
                    }
                    Button("Wikipedia") {
                        if let page = URL(string: MarkingKt.wikipedia(text: text, languages: entry?.languages ?? [])) { openURL(page) }
                    }
                }
            }
            .fontWeight(.semibold)
            .frame(minHeight: 40)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(.regularMaterial, in: .rect(cornerRadius: 16))
        .shadow(color: .black.opacity(0.2), radius: 8, y: 2)
    }
}

struct DictionaryPage: UIViewControllerRepresentable {
    let word: String

    func makeUIViewController(context _: Context) -> UIReferenceLibraryViewController {
        UIReferenceLibraryViewController(term: word)
    }

    func updateUIViewController(_: UIReferenceLibraryViewController, context _: Context) {}
}

struct MarkView: View {
    let model: Model
    let entry: Entry?
    let mark: Marking
    @Environment(\.dismiss) private var dismiss
    @State private var note: String
    @State private var removed = false
    @State private var sharing: Sharing?

    init(model: Model, entry: Entry?, mark: Marking) {
        self.model = model
        self.entry = entry
        self.mark = mark
        _note = State(initialValue: mark.note ?? "")
    }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    if !mark.text.isEmpty { Quoted(mark: mark, lines: 6) }
                    if let ink = mark.ink { Inks(chosen: ink) { model.catalog.change(mark: mark.with(ink: $0, note: note)) } }
                    TextField("Note", text: $note, axis: .vertical)
                        .lineLimit(2 ... 10)
                        .textFieldStyle(.roundedBorder)
                    HStack {
                        Button("Remove", role: .destructive) {
                            removed = true
                            model.catalog.remove(mark: mark)
                            dismiss()
                        }
                        Spacer()
                        if !mark.text.isEmpty, entry != nil { Button("Share") { sharing = Sharing(id: mark.text) } }
                    }
                }
                .padding()
            }
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        .presentationDetents([.medium, .large])
        .sheet(item: $sharing) { sharing in
            if let entry { ShareView(model: model, text: sharing.id, entry: entry) }
        }
        .onDisappear {
            if !removed, note != mark.note ?? "" { model.catalog.change(mark: mark.with(ink: mark.ink, note: note)) }
        }
    }
}

struct Quoted: View {
    let mark: Marking
    let lines: Int

    var body: some View {
        HStack(spacing: 12) {
            if let ink = mark.ink { Capsule().fill(Color(argb: ink.color)).frame(width: 4) }
            Text(mark.text.trimmingCharacters(in: .whitespacesAndNewlines))
                .fontDesign(.serif)
                .lineLimit(lines)
        }
        .fixedSize(horizontal: false, vertical: true)
    }
}

struct MarksView: View {
    let model: Model
    let entry: Entry?
    let marks: [Marking]
    let page: (Double) -> Int?
    let onOpen: ((Marking) -> Void)?
    @State private var editing: MarkRef?

    var body: some View {
        List {
            if marks.contains(where: { !$0.isBookmark || $0.note != nil }) {
                ShareLink(item: MarkingKt.toMarkdown(marks, title: entry?.title ?? "", authors: entry?.authors ?? [])) {
                    Label("Export all", systemImage: "square.and.arrow.up")
                }
            }
            ForEach(marks, id: \.id) { mark in
                HStack(spacing: 12) {
                    Button { open(mark) } label: { MarkRow(mark: mark, page: page).contentShape(.rect) }
                        .buttonStyle(.plain)
                    if onOpen != nil {
                        Button("Edit", systemImage: "pencil") { editing = MarkRef(id: mark.id) }
                            .labelStyle(.iconOnly)
                            .buttonStyle(.borderless)
                            .foregroundStyle(.secondary)
                    }
                }
                .swipeActions { Button("Remove", role: .destructive) { model.catalog.remove(mark: mark) } }
            }
        }
        .overlay {
            if marks.isEmpty {
                Text("Hold a word to highlight text. The bookmark at the top marks a page.")
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .padding(32)
            }
        }
        .sheet(item: $editing) { editing in
            if let mark = marks.first(where: { $0.id == editing.id }) { MarkView(model: model, entry: entry, mark: mark) }
        }
    }

    private func open(_ mark: Marking) {
        if let onOpen { onOpen(mark) } else { editing = MarkRef(id: mark.id) }
    }
}

struct MarkRow: View {
    let mark: Marking
    var page: (Double) -> Int? = { _ in nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                if mark.isBookmark { Image(systemName: "bookmark.fill").accessibilityLabel("Bookmark") }
                Text(mark.chapter ?? "").lineLimit(1)
                Spacer(minLength: 0)
                if let at = mark.place?.totalProgression {
                    Text(page(at).map { "\($0)" } ?? at.formatted(.percent.precision(.fractionLength(0))))
                }
            }
            .font(.footnote)
            .foregroundStyle(.secondary)
            if !mark.text.isEmpty { Quoted(mark: mark, lines: 3) }
            if let note = mark.note { Text(note).font(.subheadline).lineLimit(3) }
        }
    }
}

private extension Ink {
    var label: String {
        switch self {
        case .yellow: "Yellow"
        case .green: "Green"
        case .blue: "Blue"
        case .pink: "Pink"
        case .purple: "Purple"
        }
    }
}

private extension Marking {
    func with(ink: Ink?, note: String?) -> Marking {
        doCopy(
            id: id,
            book: book,
            place: place,
            before: before,
            text: text,
            after: after,
            ink: ink,
            note: note,
            chapter: chapter,
            created: created
        )
    }
}
