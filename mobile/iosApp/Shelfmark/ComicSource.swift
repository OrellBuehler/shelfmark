import ReadiumShared
import Shared
import UIKit

final class ComicSource: Source {
    private let container: any Container
    private let pictures: [AnyURL]
    let sheets: Sheets
    let chapters: [Chapter] = []
    let isText = false

    init?(_ container: any Container) {
        let entries = Dictionary(container.entries.map { ($0.path, $0) }) { first, _ in first }
        pictures = SheetsKt.comicPages(Array(entries.keys)).compactMap { entries[$0] }
        guard !pictures.isEmpty else { return nil }
        self.container = container
        sheets = Sheets(count: Int32(pictures.count))
    }

    func data(_ index: Int) async -> Data? {
        guard case let .success(data)? = await container[pictures[index]]?.read() else { return nil }
        return data
    }

    func size(_: Int, _ data: Data?) -> CGSize? {
        guard
            let image = data.flatMap({ CGImageSourceCreateWithData($0 as CFData, nil) }),
            let facts = CGImageSourceCopyPropertiesAtIndex(image, 0, nil) as? [CFString: Any],
            let width = facts[kCGImagePropertyPixelWidth] as? CGFloat,
            let height = facts[kCGImagePropertyPixelHeight] as? CGFloat
        else { return nil }
        return CGSize(width: width, height: height)
    }

    func draw(_: Int, _ data: Data?, size: CGSize, in _: CGContext) {
        data.flatMap { UIImage(data: $0) }?.draw(in: CGRect(origin: .zero, size: size))
    }

    func search(_: Int, _: NSRegularExpression) -> [TextHit] { [] }
}
