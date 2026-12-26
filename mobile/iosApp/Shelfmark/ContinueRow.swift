import Shared
import SwiftUI

struct ContinueRow: View {
    @Binding var open: OpenBook?
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @State private var opens = false

    var body: some View {
        if !model.started.isEmpty {
            Strip(title: "Continue", onAll: nil) {
                ForEach(model.started, id: \.entry.id) { book in
                    Button { resume(book) } label: {
                        ContinueCard(
                            book: book,
                            left: book.listens ? nil : model.catalog.timeLeft(id: book.entry.id),
                            download: model.progress(of: book.entry.id)
                        )
                    }
                    .buttonStyle(.plain)
                    .disabled(opens)
                    .accessibilityLabel(book.label)
                }
            }
        }
    }

    private func resume(_ book: Started) {
        if book.listens {
            model.catalog.player.open(entry: book.entry, at: nil)
            return
        }
        opens = true
        Task {
            open = await model.open(book.entry, dark: scheme == .dark)
            opens = false
        }
    }
}

private struct ContinueCard: View {
    let book: Started
    let left: String?
    let download: Double?
    @Environment(\.palette) private var palette

    var body: some View {
        let muted = Color(argb: palette.muted)
        HStack(spacing: 14) {
            CoverView(entry: book.entry, titled: false).frame(width: 76)
            VStack(alignment: .leading, spacing: 2) {
                Text(book.entry.title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color(argb: palette.ink))
                    .lineLimit(2)
                Text(book.entry.byline).font(.caption).foregroundStyle(muted)
                ProgressView(value: download ?? min(max(book.fraction, 0), 1))
                    .padding(.top, 10)
                    .padding(.bottom, 4)
                HStack(spacing: 6) {
                    Image(systemName: book.listens ? "headphones" : "book").font(.caption2)
                    Text(download == nil ? [book.text, left].compactMap { $0 }.joined(separator: " · ") : "Downloading").font(.caption)
                }
                .foregroundStyle(muted)
            }
            .lineLimit(1)
        }
        .multilineTextAlignment(.leading)
        .padding(12)
        .frame(width: 300, alignment: .leading)
        .background(Color(argb: palette.surface), in: .rect(cornerRadius: 20))
        .contentShape(.rect)
    }
}
