import Shared
import SwiftUI

struct Sharing: Identifiable {
    let id: String
}

struct ShareView: View {
    let model: Model
    let text: String
    let entry: Entry
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    @State private var cover: UIImage?
    @State private var picture: Image?

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 16) {
                    card.shadow(color: .black.opacity(0.15), radius: 6)
                    HStack(spacing: 12) {
                        ShareLink(item: MarkingKt.signed(text: text, title: entry.title, authors: entry.authors)) {
                            Text("Text").frame(maxWidth: .infinity)
                        }
                        .buttonStyle(.bordered)
                        if let picture {
                            ShareLink(item: picture, preview: SharePreview(entry.title, image: picture)) {
                                Text("Picture").foregroundStyle(Color(argb: scheme.palette.onAccent)).frame(maxWidth: .infinity)
                            }
                            .buttonStyle(.borderedProminent)
                        }
                    }
                    .controlSize(.large)
                }
                .padding()
            }
            .navigationTitle("Share")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
        }
        .task {
            if entry.hasCover { cover = await model.cover(entry, width: 400) }
            let renderer = ImageRenderer(content: card.frame(width: 360))
            renderer.scale = 3
            picture = renderer.uiImage.map { Image(uiImage: $0) }
        }
    }

    private var card: some View { QuoteCard(text: text, entry: entry, cover: cover) }
}

private struct QuoteCard: View {
    let text: String
    let entry: Entry
    let cover: UIImage?

    var body: some View {
        VStack(alignment: .leading, spacing: 24) {
            Text("“\(text.trimmingCharacters(in: .whitespacesAndNewlines))”")
                .font(.system(size: text.count > 280 ? 17 : 22, design: .serif))
                .lineSpacing(6)
                .fixedSize(horizontal: false, vertical: true)
            HStack(spacing: 16) {
                if let cover {
                    Image(uiImage: cover)
                        .resizable()
                        .scaledToFill()
                        .frame(width: 48, height: 72)
                        .clipShape(.rect(cornerRadius: 6))
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text(entry.title).font(.system(size: 16, weight: .semibold))
                    Text(entry.byline).font(.system(size: 14)).opacity(0.7)
                }
            }
        }
        .foregroundStyle(Color(argb: Paper.light.ink))
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(24)
        .background(Color(argb: Paper.light.background))
    }
}
