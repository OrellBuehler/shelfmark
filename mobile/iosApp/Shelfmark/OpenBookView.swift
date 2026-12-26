import Shared
import SwiftUI

struct OpenBookView: View {
    let model: Model
    let open: OpenBook
    @Environment(\.palette) private var palette

    var body: some View {
        open.engine.view(model: model, book: open.book).tint(Color(argb: palette.accent))
    }
}

private extension ReaderPages {
    func view(model: Model, book: Book) -> AnyView {
        AnyView(ReaderView(model: model, book: book, engine: self))
    }
}
