import Shared
import SwiftUI

struct ContinueRow: View {
    @Binding var open: OpenBook?
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @Environment(\.palette) private var palette
    @State private var opens = false

    var body: some View {
        if !model.started.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text("Continue")
                    .font(.headline)
                    .foregroundStyle(Color(argb: palette.ink))
                    .accessibilityAddTraits(.isHeader)
                ScrollView(.horizontal) {
                    LazyHStack(spacing: 12) {
                        ForEach(model.started, id: \.entry.id) { book in
                            Button { resume(book) } label: { ContinueCard(book: book, download: model.progress(of: book.entry.id)) }
                                .buttonStyle(.plain)
                                .disabled(opens)
                                .accessibilityLabel(book.label)
                        }
                    }
                    .padding(.horizontal)
                }
                .scrollIndicators(.hidden)
                .fixedSize(horizontal: false, vertical: true)
                .padding(.horizontal, -16)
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
    let download: Double?
    @Environment(\.palette) private var palette

    var body: some View {
        HStack(spacing: 12) {
            CoverView(entry: book.entry, titled: false).frame(width: 52)
            VStack(alignment: .leading, spacing: 0) {
                Text(book.entry.title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color(argb: palette.ink))
                Text(book.entry.byline)
                    .font(.caption)
                    .foregroundStyle(Color(argb: palette.muted))
                ProgressView(value: download ?? min(max(book.fraction, 0), 1))
                    .padding(.top, 10)
                    .padding(.bottom, 5)
                Text(download == nil ? book.text : "Downloading")
                    .font(.caption2)
                    .foregroundStyle(Color(argb: palette.muted))
            }
            .lineLimit(1)
        }
        .padding(10)
        .frame(width: 256, alignment: .leading)
        .background(Color(argb: palette.surface), in: .rect(cornerRadius: 16))
        .contentShape(.rect)
    }
}
