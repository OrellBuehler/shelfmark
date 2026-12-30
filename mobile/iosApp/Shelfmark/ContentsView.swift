import Shared
import SwiftUI

private let shortest = 2
private let most = 500

struct ContentsView<Pages: ReaderPages>: View {
    let engine: Pages
    let current: Chapter?
    @ObservedObject var finder: Finder
    let reading: Reading
    let marks: MarksView
    let onJump: ((Pages) -> Void) -> Void
    @State private var showsMarks = false
    @State private var chooses = false
    @State private var counts: [Bool] = []

    var body: some View {
        NavigationStack {
            Group {
                if finder.active { found } else if showsMarks { marks } else { chapters }
            }
            .navigationTitle("Contents")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .principal) {
                    Picker("Contents", selection: $showsMarks) {
                        Text("Contents").tag(false)
                        Text("Highlights").tag(true)
                    }
                    .pickerStyle(.segmented)
                    .fixedSize()
                }
            }
            .modifier(Search(text: $finder.text, isOn: engine.sheets?.isText ?? true))
            .onChange(of: showsMarks) { finder.text = "" }
            .task(id: finder.text) { await finder.find(in: engine) }
        }
    }

    private func page(_ progress: Double) -> Int? { reading.page(at: progress)?.intValue }

    private var chapters: some View {
        ScrollViewReader { list in
            List {
                ForEach(Array(engine.chapters.enumerated()), id: \.offset) { index, chapter in
                    row(chapter, index, counted: counts.count <= index || counts[index])
                }
            }
            .safeAreaInset(edge: .bottom) {
                if chooses {
                    Text("Untick what you don't want to read, such as an appendix. "
                        + "It then doesn't count for the pages and the time left.")
                        .font(.footnote)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding()
                        .background(.bar)
                }
            }
            .overlay { if engine.chapters.isEmpty { Text("This book has no contents.").foregroundStyle(.secondary) } }
            .toolbar {
                if !engine.chapters.isEmpty {
                    Button(chooses ? "Done" : "Leave sections out", systemImage: chooses ? "checkmark" : "checklist") { chooses.toggle() }
                }
            }
            .onAppear {
                count()
                if let index = engine.chapters.firstIndex(where: { $0 == current }) { list.scrollTo(index, anchor: .center) }
            }
        }
    }

    private func count() {
        counts = reading.counts(chapters: engine.chapters).map(\.boolValue)
    }

    private func row(_ chapter: Chapter, _ index: Int, counted: Bool) -> some View {
        Button {
            if chooses {
                reading.setCounts(chapters: engine.chapters, index: Int32(index), on: !counted)
                count()
            } else {
                onJump { $0.goTo(chapter: chapter) }
            }
        } label: {
            HStack(spacing: 16) {
                if chooses {
                    Image(systemName: counted ? "checkmark.circle.fill" : "circle")
                        .foregroundStyle(counted ? AnyShapeStyle(.tint) : AnyShapeStyle(.secondary))
                }
                Text(chapter.title)
                    .fontWeight(chapter == current ? .bold : .regular)
                    .foregroundStyle(counted ? Color.primary : Color.secondary)
                Spacer(minLength: 0)
                if let number = chapter.start.flatMap({ page($0.doubleValue) }) {
                    Text("\(number)").foregroundStyle(Color.secondary)
                }
            }
        }
        .accessibilityAddTraits(chooses && counted ? .isSelected : [])
        .padding(.leading, CGFloat(chapter.level) * 16)
    }

    private var found: some View {
        List(Array(finder.found.enumerated()), id: \.offset) { _, found in
            Button { onJump { $0.show(found) } } label: {
                PassageRow(
                    chapter: found.chapter,
                    at: page(found.progress).map { "\($0)" } ?? found.progress.formatted(.percent.precision(.fractionLength(0))),
                    before: found.before,
                    text: found.text,
                    after: found.after
                )
            }
        }
        .overlay {
            if finder.found.isEmpty {
                if finder.searches { ProgressView() } else { Text("Nothing found.").foregroundStyle(.secondary) }
            }
        }
    }
}

struct PassageRow: View {
    let chapter: String?
    let at: String
    let before: String
    let text: String
    let after: String
    var lines = 3
    var ink = Color.primary
    var muted = Color.secondary
    var accent = Color.accentColor

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 16) {
                Text(chapter ?? "").lineLimit(1)
                Spacer(minLength: 0)
                Text(at)
            }
            .font(.footnote)
            .fontDesign(.default)
            .foregroundStyle(muted)
            (Text(before) + Text(text).bold().foregroundColor(accent) + Text(after))
                .foregroundStyle(ink)
                .lineLimit(lines)
        }
    }
}

private struct Search: ViewModifier {
    @Binding var text: String
    let isOn: Bool

    func body(content: Content) -> some View {
        if isOn {
            content
                .searchable(text: $text, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search in this book")
                .autocorrectionDisabled()
        } else {
            content
        }
    }
}

@MainActor
final class Finder: ObservableObject {
    @Published var text = ""
    @Published private(set) var found: [Found] = []
    @Published private(set) var searches = false
    private var last: String?

    var active: Bool { words.count >= shortest }
    private var words: String { text.trimmingCharacters(in: .whitespaces) }

    func find(in engine: any ReaderPages) async {
        let wanted = text
        guard wanted != last else { return }
        found = []
        searches = active
        last = nil
        guard active else { return }
        try? await Task.sleep(for: .milliseconds(300))
        guard !Task.isCancelled else { return }
        for await matches in engine.search(words) {
            found += matches
            if found.count >= most { break }
        }
        guard !Task.isCancelled else { return }
        searches = false
        last = wanted
    }
}
