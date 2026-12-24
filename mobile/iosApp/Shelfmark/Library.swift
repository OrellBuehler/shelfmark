import Foundation
import ReadiumShared
import ReadiumStreamer
import Shared

struct OpenBook: Identifiable {
    let book: Book
    let engine: ReadiumEngine
    var id: String { book.path }
}

@MainActor
final class Library {
    let shelf: Shelf
    private let assets: AssetRetriever
    private let opener: PublicationOpener

    init(folder: Foundation.URL) {
        shelf = Shelf(folder: folder.path)
        let http = DefaultHTTPClient()
        assets = AssetRetriever(httpClient: http)
        opener = PublicationOpener(
            parser: DefaultPublicationParser(
                httpClient: http,
                assetRetriever: assets,
                pdfFactory: DefaultPDFDocumentFactory()
            )
        )
    }

    func open(_ book: Book) async -> OpenBook? {
        guard
            let url = Foundation.URL(filePath: book.path).anyURL.absoluteURL,
            case let .success(asset) = await assets.retrieve(url: url),
            case let .success(publication) = await opener.open(asset: asset, allowUserInteraction: false, sender: nil),
            let engine = try? ReadiumEngine(publication: publication, place: shelf.place(book: book), look: shelf.look())
        else { return nil }
        return OpenBook(book: book, engine: engine)
    }
}
