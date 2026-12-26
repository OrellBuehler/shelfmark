import Shared
import SwiftUI

struct BrowseView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var kind: Kind
    @State private var search = ""

    init(kind: Kind) {
        _kind = State(initialValue: kind)
    }

    var body: some View {
        let found = model.catalog.find(kind: kind, search: search)
        ScrollView {
            LazyVStack(alignment: .leading, spacing: 16) {
                Picker("Browse", selection: $kind) {
                    ForEach([Kind.authors, .series, .tags, .saved], id: \.self) { Text($0.label).tag($0) }
                }
                .pickerStyle(.segmented)
                ForEach(found, id: \.pick) { choice in
                    NavigationLink(value: Route.shelf(choice.pick)) { ChoiceLine(choice: choice) }
                        .buttonStyle(.plain)
                }
                if found.isEmpty {
                    Text("Nothing found.")
                        .foregroundStyle(Color(argb: palette.muted))
                        .frame(maxWidth: .infinity)
                        .padding(.vertical, 48)
                }
            }
            .padding([.horizontal, .bottom])
        }
        .background(Color(argb: palette.background))
        .navigationTitle(kind.label)
        .navigationBarTitleDisplayMode(.inline)
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search")
        .autocorrectionDisabled()
    }
}

private struct ChoiceLine: View {
    let choice: Choice
    @Environment(\.palette) private var palette

    var body: some View {
        HStack(spacing: 14) {
            if choice.books.isEmpty {
                Image(systemName: choice.pick.kind.image).frame(width: 24).foregroundStyle(Color(argb: palette.accent))
            } else {
                stack
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(choice.pick.name)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color(argb: palette.ink))
                    .lineLimit(2)
                if !choice.text.isEmpty { Muted(text: choice.text) }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Image(systemName: "chevron.right")
                .font(.footnote.weight(.semibold))
                .foregroundStyle(Color(argb: palette.muted))
        }
        .multilineTextAlignment(.leading)
        .contentShape(.rect)
    }

    private var stack: some View {
        ZStack(alignment: .leading) {
            ForEach(Array(choice.books.enumerated().reversed()), id: \.element.id) { index, entry in
                CoverView(entry: entry, titled: false)
                    .frame(width: 44)
                    .overlay { RoundedRectangle(cornerRadius: 8).strokeBorder(Color(argb: palette.background), lineWidth: 1.5) }
                    .padding(.leading, CGFloat(index) * 14)
            }
        }
        .frame(width: 72, alignment: .leading)
    }
}
