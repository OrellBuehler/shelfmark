import Shared
import SwiftUI

struct OpenBookView: View {
    let model: Model
    @State var open: OpenBook

    var body: some View {
        open.engine.view(model: model, book: open.book, onReopen: reopen).id(ObjectIdentifier(open.engine))
    }

    private func reopen() {
        Task {
            if let next = await model.open(open.book) { open = next }
        }
    }
}

private extension ReaderPages {
    func view(model: Model, book: Book, onReopen: @escaping () -> Void) -> AnyView {
        AnyView(ReaderView(model: model, book: book, engine: self, onReopen: onReopen))
    }
}
