import Shared
import SwiftUI

struct CoverView: View {
    let entry: Entry
    var width: Int32 = 400
    var titled = true
    @EnvironmentObject private var model: Model

    var body: some View {
        Sleeve(
            title: entry.title,
            byline: entry.byline,
            paint: entry.paint,
            image: entry.pictured ? model.key(entry, width) : nil,
            whole: entry.isAudiobook,
            titled: titled,
            load: { await model.cover(entry, width: width) }
        )
    }
}

struct TipCover: View {
    let tip: Tip
    @EnvironmentObject private var model: Model

    var body: some View {
        Sleeve(
            title: tip.title,
            byline: tip.byline,
            paint: tip.paint,
            image: tip.coverUrl,
            whole: tip.isAudiobook,
            load: { await model.picture(tip.coverUrl) }
        )
    }
}

private struct Sleeve: View {
    let title: String
    let byline: String
    let paint: Int64
    let image: String?
    var whole = false
    var titled = true
    let load: () async -> UIImage?
    @EnvironmentObject private var model: Model
    @State private var loaded: UIImage?
    @State private var missing = false

    var body: some View {
        let ready = loaded ?? image.flatMap { model.ready($0) }
        Color(argb: paint)
            .overlay {
                if let ready {
                    Image(uiImage: ready).resizable().aspectRatio(contentMode: whole ? .fit : .fill)
                } else if titled, missing || image == nil {
                    VStack(alignment: .leading) {
                        Text(title).font(.system(.headline, design: .serif)).lineLimit(4)
                        Spacer(minLength: 0)
                        Text(byline).font(.caption2).opacity(0.8).lineLimit(2)
                    }
                    .foregroundStyle(.white)
                    .padding(10)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                }
            }
            .aspectRatio(2 / 3, contentMode: .fit)
            .clipShape(.rect(cornerRadius: 8))
            .accessibilityHidden(true)
            .task(id: image) {
                guard image != nil else { return }
                loaded = await load()
                missing = loaded == nil
            }
    }
}
