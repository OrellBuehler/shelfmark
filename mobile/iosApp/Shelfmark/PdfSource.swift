import PDFKit
import Shared

private let around = 60

final class PdfSource: Source {
    private let pdf: PDFDocument
    let sheets: Sheets
    let chapters: [Chapter]
    let isText = true

    init?(path: String) {
        guard let pdf = PDFDocument(url: Foundation.URL(filePath: path)), !pdf.isLocked, pdf.pageCount > 0 else { return nil }
        let sheets = Sheets(count: Int32(pdf.pageCount))
        self.pdf = pdf
        self.sheets = sheets
        chapters = pdf.outlineRoot.map { $0.chapters(in: pdf, sheets, level: 0) } ?? []
    }

    func data(_: Int) async -> Data? { nil }

    func size(_ index: Int, _: Data?) -> CGSize? {
        pdf.page(at: index)?.size
    }

    func draw(_ index: Int, _: Data?, size: CGSize, in context: CGContext) {
        guard let page = pdf.page(at: index) else { return }
        context.translateBy(x: 0, y: size.height)
        context.scaleBy(x: size.width / page.size.width, y: -size.height / page.size.height)
        page.draw(with: .cropBox, to: context)
    }

    func search(_ index: Int, _ words: NSRegularExpression) -> [TextHit] {
        guard let page = pdf.page(at: index), let text = page.string.map({ $0 as NSString }) else { return [] }
        let turn = page.transform(for: .cropBox)
        let size = page.size
        return words.matches(in: text as String, range: NSRange(location: 0, length: text.length)).map { match in
            let (start, end) = (match.range.location, match.range.location + match.range.length)
            let from = max(start - around, 0)
            let lines = page.selection(for: match.range)?.selectionsByLine() ?? []
            return TextHit(
                snippet: Snippet(
                    before: text.substring(with: NSRange(location: from, length: start - from)),
                    text: text.substring(with: match.range),
                    after: text.substring(with: NSRange(location: end, length: min(around, text.length - end)))
                ),
                areas: lines.map { line in
                    let area = line.bounds(for: page).applying(turn)
                    return CGRect(
                        x: area.minX / size.width,
                        y: 1 - area.maxY / size.height,
                        width: area.width / size.width,
                        height: area.height / size.height
                    )
                }
            )
        }
    }
}

private extension PDFPage {
    var size: CGSize {
        let box = bounds(for: .cropBox).size
        return rotation % 180 == 0 ? box : CGSize(width: box.height, height: box.width)
    }
}

private extension PDFOutline {
    func chapters(in pdf: PDFDocument, _ sheets: Sheets, level: Int32) -> [Chapter] {
        (0 ..< numberOfChildren).compactMap { child(at: $0) }.flatMap { entry -> [Chapter] in
            let target = entry.destination ?? (entry.action as? PDFActionGoTo)?.destination
            let index = target?.page.map { pdf.index(for: $0) } ?? NSNotFound
            let title = entry.label?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            let own = index == NSNotFound || title.isEmpty ? [] : [sheets.chapter(title: title, index: Int32(index), level: level)]
            return own + entry.chapters(in: pdf, sheets, level: level + 1)
        }
    }
}
