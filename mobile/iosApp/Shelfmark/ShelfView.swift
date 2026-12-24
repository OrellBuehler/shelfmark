import Shared
import SwiftUI

struct ShelfView: View {
    @Environment(\.colorScheme) private var scheme
    @StateObject private var library = Library()
    @State private var open: OpenBook?
    @State private var adding = false
    @State private var failed = false

    var body: some View {
        let palette = scheme.palette
        NavigationStack {
            List(library.books, id: \.path) { book in
                Button {
                    Task {
                        open = await library.open(book)
                        failed = open == nil
                    }
                } label: {
                    HStack {
                        Text(book.title)
                            .foregroundStyle(Color(argb: palette.ink))
                        Spacer()
                        if let place = library.shelf.place(book: book) {
                            Text(place.totalProgression, format: .percent.precision(.fractionLength(0)))
                                .foregroundStyle(Color(argb: palette.muted))
                        }
                    }
                    .padding(.vertical, 8)
                }
                .listRowBackground(Color(argb: palette.surface))
            }
            .overlay {
                if library.books.isEmpty {
                    Text("No books yet")
                }
            }
            .scrollContentBackground(.hidden)
            .background(Color(argb: palette.background))
            .navigationTitle("Shelfmark")
            .toolbar {
                Button("Add book", systemImage: "plus") { adding = true }
            }
        }
        .tint(Color(argb: palette.accent))
        .fileImporter(isPresented: $adding, allowedContentTypes: [.epub]) { result in
            if case let .success(url) = result { library.add(url) }
        }
        .fullScreenCover(item: $open, onDismiss: library.reload) { open in
            OpenBookView(library: library, open: open)
                .tint(Color(argb: palette.accent))
        }
        .alert("This book can't be opened.", isPresented: $failed) {}
    }
}

private struct OpenBookView: View {
    let library: Library
    @State var open: OpenBook

    var body: some View {
        open.engine.view(shelf: library.shelf, book: open.book, onReopen: reopen).id(ObjectIdentifier(open.engine))
    }

    private func reopen() {
        Task {
            if let next = await library.open(open.book) { open = next }
        }
    }
}

private extension ReaderPages {
    func view(shelf: Shelf, book: Book, onReopen: @escaping () -> Void) -> AnyView {
        AnyView(ReaderView(shelf: shelf, book: book, engine: self, onReopen: onReopen))
    }
}
