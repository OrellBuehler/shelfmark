import Shared
import SwiftUI

private struct Practice: Identifiable {
    let id = UUID()
    let cards: [Vocable]
}

struct WordsView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @State private var looked: Word?
    @State private var practice: Practice?

    var body: some View {
        let palette = scheme.palette
        let due = model.catalog.due()
        List {
            Section {
                ForEach(model.words, id: \.word) { row($0) }
            } header: {
                if !model.words.isEmpty {
                    start(due)
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 12)
                        .textCase(nil)
                }
            }
            .listRowBackground(Color(argb: palette.surface))
        }
        .scrollContentBackground(.hidden)
        .background(Color(argb: palette.background))
        .overlay {
            if model.words.isEmpty {
                Text("Words you look up while reading appear here.")
                    .foregroundStyle(Color(argb: palette.muted))
                    .multilineTextAlignment(.center)
                    .padding(32)
            }
        }
        .navigationTitle("Words")
        .navigationBarTitleDisplayMode(.inline)
        .sheet(item: $looked) { DictionaryPage(word: $0.id).ignoresSafeArea() }
        .sheet(item: $practice) { PracticeView(cards: $0.cards) }
    }

    @ViewBuilder private func start(_ due: [Vocable]) -> some View {
        if due.isEmpty {
            Text("Nothing to practise now. Words come back after a while.")
                .font(.subheadline)
                .foregroundStyle(Color(argb: scheme.palette.muted))
                .multilineTextAlignment(.center)
        } else {
            Button { practice = Practice(cards: due) } label: {
                Text(due.count == 1 ? "Practise 1 word" : "Practise \(due.count) words")
                    .font(.headline)
                    .foregroundStyle(Color(argb: scheme.palette.onAccent))
            }
            .buttonStyle(.borderedProminent)
            .buttonBorderShape(.capsule)
        }
    }

    private func row(_ word: Vocable) -> some View {
        let entry = word.book.flatMap { model.catalog.find(id: $0.int64Value) }
        return Button { looked = Word(id: word.word) } label: {
            VStack(alignment: .leading, spacing: 4) {
                Text(word.word).font(.headline)
                Sentence(word: word)
                if let entry { Text(entry.title).font(.footnote).foregroundStyle(Color(argb: scheme.palette.muted)).lineLimit(1) }
            }
            .foregroundStyle(Color(argb: scheme.palette.ink))
            .frame(maxWidth: .infinity, alignment: .leading)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .swipeActions { Button("Remove", role: .destructive) { model.catalog.remove(word: word) } }
        .contextMenu {
            Button("Look up", systemImage: "character.book.closed") { looked = Word(id: word.word) }
            if let entry { NavigationLink(value: entry.id) { Label("Open book", systemImage: "book") } }
            Button("Remove", systemImage: "trash", role: .destructive) { model.catalog.remove(word: word) }
        }
    }
}

private struct Sentence: View {
    let word: Vocable

    var body: some View {
        if !word.before.isEmpty || !word.after.isEmpty {
            (Text(word.around.before) + Text(word.word).bold() + Text(word.around.after))
                .fontDesign(.serif)
                .lineLimit(4)
        }
    }
}

private struct PracticeView: View {
    let cards: [Vocable]
    @EnvironmentObject private var model: Model
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    @State private var at = 0
    @State private var looked: Word?

    var body: some View {
        let palette = scheme.palette
        let card = cards[at]
        NavigationStack {
            VStack(spacing: 16) {
                Spacer()
                Text(card.word).font(.largeTitle).foregroundStyle(Color(argb: palette.ink)).multilineTextAlignment(.center)
                Sentence(word: card).foregroundStyle(Color(argb: palette.ink))
                if let book = card.book, let entry = model.catalog.find(id: book.int64Value) {
                    Text(entry.title).font(.footnote).foregroundStyle(Color(argb: palette.muted)).lineLimit(1)
                }
                Button("Look up") { looked = Word(id: card.word) }.padding(.top, 8)
                Spacer()
                HStack(spacing: 16) {
                    Button { answer(false) } label: { Text("Forgot").frame(maxWidth: .infinity) }.buttonStyle(.bordered)
                    Button { answer(true) } label: {
                        Text("Got it").foregroundStyle(Color(argb: palette.onAccent)).frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                }
                .controlSize(.large)
            }
            .padding(24)
            .frame(maxWidth: 560)
            .frame(maxWidth: .infinity)
            .background(Color(argb: palette.background))
            .navigationTitle("\(at + 1) of \(cards.count)")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        .sheet(item: $looked) { DictionaryPage(word: $0.id).ignoresSafeArea() }
    }

    private func answer(_ known: Bool) {
        model.catalog.answer(word: cards[at], known: known)
        if at + 1 < cards.count { at += 1 } else { dismiss() }
    }
}
