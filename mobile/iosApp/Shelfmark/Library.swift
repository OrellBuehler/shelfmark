import Foundation
import Shared

struct OpenBook: Identifiable {
    let book: Book
    let engine: any ReaderPages
    var id: String { book.path }
}

@MainActor
final class Library {
    let shelf: Shelf

    init(folder: URL) {
        shelf = Shelf(folder: folder.path)
    }

    func open(_ book: Book, place: Place?, dark: Bool) async -> OpenBook? {
        let look = shelf.look().shown(dark: dark, minute: .minuteOfDay)
        switch URL(filePath: book.path).pathExtension {
        case "pdf": return await sheets(book, place, look) { PdfSource(path: book.path) }
        case "cbz": return await sheets(book, place, look) { ComicSource(path: book.path) }
        default: return (try? RustEngine(path: book.path, place: place, look: look)).map { OpenBook(book: book, engine: $0) }
        }
    }

    private func sheets(_ book: Book, _ place: Place?, _ look: Look, _ read: @escaping @Sendable () -> (any Source)?) async -> OpenBook? {
        await Task.detached { read() }.value.map { OpenBook(book: book, engine: SheetEngine($0, place: place, look: look)) }
    }
}
