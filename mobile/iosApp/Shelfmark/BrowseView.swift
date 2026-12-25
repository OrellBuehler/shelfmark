import Shared
import SwiftUI

struct BrowseView: View {
    let onPick: (Pick) -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @Environment(\.dismiss) private var dismiss
    @State private var kind = Kind.authors
    @State private var search = ""
    @State private var found: [Choice] = []

    var body: some View {
        let palette = scheme.palette
        NavigationStack {
            List(found, id: \.pick) { choice in
                Button {
                    onPick(choice.pick)
                    dismiss()
                } label: {
                    HStack {
                        Text(choice.pick.name)
                            .foregroundStyle(Color(argb: palette.ink))
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if let count = choice.count {
                            Text(count.intValue, format: .number)
                                .foregroundStyle(Color(argb: palette.muted))
                        }
                    }
                }
                .listRowBackground(Color(argb: palette.surface))
            }
            .id(kind)
            .overlay {
                if found.isEmpty { Text("Nothing found.").foregroundStyle(Color(argb: palette.muted)) }
            }
            .scrollContentBackground(.hidden)
            .background(Color(argb: palette.background))
            .safeAreaInset(edge: .top) {
                Picker("Browse", selection: $kind) {
                    Text("Authors").tag(Kind.authors)
                    Text("Series").tag(Kind.series)
                    Text("Tags").tag(Kind.tags)
                    Text("Status").tag(Kind.status)
                    Text("Saved").tag(Kind.saved)
                }
                .pickerStyle(.segmented)
                .padding([.horizontal, .bottom])
                .background(Color(argb: palette.background))
            }
            .navigationTitle("Browse")
            .navigationBarTitleDisplayMode(.inline)
            .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always))
            .autocorrectionDisabled()
            .toolbar { Button("Close", systemImage: "xmark") { dismiss() } }
            .onChange(of: kind, initial: true) { find() }
            .onChange(of: search) { find() }
            .onChange(of: model.choices) { find() }
        }
        .tint(Color(argb: palette.accent))
    }

    private func find() {
        found = model.catalog.find(kind: kind, search: search)
    }
}
