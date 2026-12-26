import Shared
import SwiftUI

struct ShelfView: View {
    let pick: Pick
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var entries: [Entry]?
    @State private var problem: Problem?
    @State private var signsIn = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                ConnectionNotice(problem: problem) { signsIn = true }
                if let entries, !entries.isEmpty {
                    Muted(text: entries.count == 1 ? "1 book" : "\(entries.count) books")
                    BooksGrid(entries: entries, numbered: pick.kind == .series)
                }
            }
            .padding([.horizontal, .bottom])
        }
        .overlay {
            if entries == nil, problem == nil {
                Loading()
            } else if entries?.isEmpty == true {
                Text("No books found.").foregroundStyle(Color(argb: palette.muted))
            }
        }
        .background(Color(argb: palette.background))
        .navigationTitle(pick.name)
        .navigationBarTitleDisplayMode(.inline)
        .toolbar { LayoutButton() }
        .task { for await found in model.catalog.books(pick: pick) { entries = found } }
        .task { problem = try? await model.catalog.load(pick: pick) }
        .sheet(isPresented: $signsIn) { SignInView { signsIn = false } }
    }
}
