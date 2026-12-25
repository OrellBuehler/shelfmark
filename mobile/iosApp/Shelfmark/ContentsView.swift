import Shared
import SwiftUI

private let shortest = 2
private let most = 500

struct ContentsView<Pages: ReaderPages>: View {
    let engine: Pages
    let current: Chapter?
    @ObservedObject var finder: Finder
    let page: (Double) -> Int?
    let marks: MarksView
    let onJump: ((Pages) -> Void) -> Void
    @State private var showsMarks = false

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
            .searchable(
                text: $finder.text,
                placement: .navigationBarDrawer(displayMode: .always),
                prompt: "Search in this book"
            )
            .autocorrectionDisabled()
            .onChange(of: showsMarks) { finder.text = "" }
            .task(id: finder.text) { await finder.find(in: engine) }
        }
    }

    private var chapters: some View {
        ScrollViewReader { list in
            List(Array(engine.chapters.enumerated()), id: \.offset) { _, chapter in
                Button { onJump { $0.goTo(chapter: chapter) } } label: {
                    HStack(spacing: 16) {
                        Text(chapter.title).fontWeight(chapter == current ? .bold : .regular)
                        Spacer(minLength: 0)
                        if let number = chapter.start.flatMap({ page($0.doubleValue) }) {
                            Text("\(number)").foregroundStyle(.secondary)
                        }
                    }
                }
                .padding(.leading, CGFloat(chapter.level) * 16)
            }
            .onAppear {
                if let index = engine.chapters.firstIndex(where: { $0 == current }) { list.scrollTo(index, anchor: .center) }
            }
        }
    }

    private var found: some View {
        List(Array(finder.found.enumerated()), id: \.offset) { _, found in
            Button { onJump { $0.show(found) } } label: {
                VStack(alignment: .leading, spacing: 4) {
                    HStack(spacing: 16) {
                        Text(found.chapter ?? "").lineLimit(1)
                        Spacer(minLength: 0)
                        Text(page(found.progress).map { "\($0)" } ?? found.progress.formatted(.percent.precision(.fractionLength(0))))
                    }
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    (Text(found.before) + Text(found.text).bold().foregroundColor(.accentColor) + Text(found.after))
                        .foregroundStyle(.primary)
                        .lineLimit(3)
                }
            }
        }
        .overlay {
            if finder.found.isEmpty {
                if finder.searches { ProgressView() } else { Text("Nothing found.").foregroundStyle(.secondary) }
            }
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
