import Combine
import Foundation
import ReadiumShared
import ReadiumStreamer
import Shared

struct OpenBook: Identifiable {
    let book: Book
    let engine: any ReaderPages
    var id: String { book.path }
}

@MainActor
final class Library: ObservableObject {
    @Published private(set) var books: [Book] = []
    let shelf = Shelf(folder: Foundation.URL.applicationSupportDirectory.appending(path: "Books").path)
    private let assets: AssetRetriever
    private let opener: PublicationOpener

    init() {
        let http = DefaultHTTPClient()
        assets = AssetRetriever(httpClient: http)
        opener = PublicationOpener(
            parser: DefaultPublicationParser(
                httpClient: http,
                assetRetriever: assets,
                pdfFactory: DefaultPDFDocumentFactory()
            )
        )
        reload()
        if books.isEmpty {
            Bundle.main.urls(forResourcesWithExtension: "epub", subdirectory: nil)?.forEach(add)
        }
    }

    func reload() {
        books = shelf.books()
    }

    func add(_ url: Foundation.URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let target = Foundation.URL(filePath: shelf.pathFor(fileName: url.lastPathComponent))
        try? FileManager.default.removeItem(at: target)
        try? FileManager.default.copyItem(at: url, to: target)
        reload()
    }

    func open(_ book: Book) async -> OpenBook? {
        let (place, look) = (shelf.place(book: book), shelf.look())
        if look.engine == .rust {
            return (try? RustEngine(path: book.path, place: place, look: look)).map { OpenBook(book: book, engine: $0) }
        }
        guard
            let url = Foundation.URL(filePath: book.path).anyURL.absoluteURL,
            case let .success(asset) = await assets.retrieve(url: url),
            case let .success(publication) = await opener.open(asset: asset, allowUserInteraction: false, sender: nil),
            let engine = try? ReadiumEngine(publication: publication, place: place, look: look)
        else { return nil }
        return OpenBook(book: book, engine: engine)
    }
}
