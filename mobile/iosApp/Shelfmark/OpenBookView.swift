import Shared
import SwiftUI

struct OpenBookView: View {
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
