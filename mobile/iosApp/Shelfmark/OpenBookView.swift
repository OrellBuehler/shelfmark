import Shared
import SwiftUI

struct OpenBookView: View {
    let model: Model
    @State var open: OpenBook
    @Environment(\.colorScheme) private var scheme
    @Environment(\.palette) private var palette

    var body: some View {
        open.engine.view(model: model, book: open.book, onReopen: reopen)
            .id(ObjectIdentifier(open.engine))
            .tint(Color(argb: palette.accent))
    }

    private func reopen() {
        Task {
            if let next = await model.open(open.book, dark: scheme == .dark) { open = next }
        }
    }
}

private extension ReaderPages {
    func view(model: Model, book: Book, onReopen: @escaping () -> Void) -> AnyView {
        AnyView(ReaderView(model: model, book: book, engine: self, onReopen: onReopen))
    }
}
