import Foundation
import Shared

struct OpenBook: Identifiable {
    let book: Book
    let at: Quote?
    let engine: any ReaderPages
    var id: String { book.path }
}

@MainActor
final class Library {
    let shelf: Shelf

    init(folder: URL) {
        shelf = Shelf(folder: folder.path)
    }

    func open(_ book: Book, place: Place?, at: Quote?, look: Look) async -> OpenBook? {
        let engine: (any ReaderPages)? = switch URL(filePath: book.path).pathExtension {
        case "pdf": await sheets(place, at, look) { PdfSource(path: book.path) }
        case "cbz": await sheets(place, at, look) { ComicSource(path: book.path) }
        default: try? RustEngine(path: book.path, place: place, at: at, look: look)
        }
        return engine.map { OpenBook(book: book, at: at, engine: $0) }
    }

    private func sheets(_ place: Place?, _ at: Quote?, _ look: Look, _ read: @escaping @Sendable () -> (any Source)?) async -> SheetEngine? {
        await Task.detached { read() }.value.map { SheetEngine($0, place: place, at: at, look: look) }
    }
}
