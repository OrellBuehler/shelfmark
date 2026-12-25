import Shared
import SwiftUI

struct CoverView: View {
    let entry: Entry
    var width: Int32 = 400
    @EnvironmentObject private var model: Model
    @State private var loaded: UIImage?
    @State private var missing = false

    var body: some View {
        let image = loaded ?? model.readyCover(entry, width: width)
        Color(argb: entry.paint)
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().scaledToFill()
                } else if missing || !entry.hasCover {
                    VStack(alignment: .leading) {
                        Text(entry.title).font(.system(.headline, design: .serif)).lineLimit(4)
                        Spacer(minLength: 0)
                        Text(entry.byline).font(.caption2).opacity(0.8).lineLimit(2)
                    }
                    .foregroundStyle(.white)
                    .padding(10)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .leading)
                }
            }
            .aspectRatio(2 / 3, contentMode: .fit)
            .clipShape(.rect(cornerRadius: 8))
            .accessibilityHidden(true)
            .task(id: entry.lastModified) {
                guard entry.hasCover else { return }
                loaded = await model.cover(entry, width: width)
                missing = loaded == nil
            }
    }
}
