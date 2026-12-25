import Shared
import UIKit

protocol Source {
    var sheets: Sheets { get }
    var chapters: [Chapter] { get }
    var isText: Bool { get }
    func data(_ index: Int) async -> Data?
    func size(_ index: Int, _ data: Data?) -> CGSize?
    func draw(_ index: Int, _ data: Data?, size: CGSize, in context: CGContext)
    func search(_ index: Int, _ words: NSRegularExpression) -> [TextHit]
}

struct TextHit {
    let snippet: Snippet
    let text: String
    let areas: [CGRect]
}

struct Picture {
    let image: UIImage
    let page: CGSize
}

actor SheetReader {
    private let source: any Source
    private var last: (index: Int, data: Data?)?

    init(_ source: any Source) {
        self.source = source
    }

    private func read(_ index: Int) async -> Data? {
        if let last, last.index == index { return last.data }
        let data = await source.data(index)
        last = (index, data)
        return data
    }

    func picture(_ index: Int, in window: CGSize, scale: CGFloat, paper: Paper) async -> Picture? {
        guard let size = await source.size(index, read(index)), size.width > 0, size.height > 0 else { return nil }
        let fit = min(window.width / size.width, window.height / size.height)
        let page = CGSize(width: size.width * fit, height: size.height * fit)
        return await part(index, page: page, area: CGRect(origin: .zero, size: page), scale: scale, paper: paper)
            .map { Picture(image: $0, page: page) }
    }

    func part(_ index: Int, page: CGSize, area: CGRect, scale: CGFloat, paper: Paper) async -> UIImage? {
        let data = await read(index)
        guard area.width >= 1, area.height >= 1, !Task.isCancelled else { return nil }
        let format = UIGraphicsImageRendererFormat()
        format.scale = scale
        format.opaque = true
        format.preferredRange = .standard
        return UIGraphicsImageRenderer(size: area.size, format: format).image { image in
            let context = image.cgContext
            let whole = CGRect(origin: .zero, size: area.size)
            context.setFillColor(gray: 1, alpha: 1)
            context.fill(whole)
            context.saveGState()
            context.translateBy(x: -area.minX, y: -area.minY)
            source.draw(index, data, size: page, in: context)
            context.restoreGState()
            if source.isText { paper.tint(whole, in: context) }
        }
    }

    func search(_ index: Int, _ words: NSRegularExpression) -> [TextHit] {
        source.search(index, words)
    }
}

private extension Paper {
    func tint(_ area: CGRect, in context: CGContext) {
        let turns = background.channels[1] < ink.channels[1]
        let (low, high) = turns ? (background.channels, ink.channels) : (ink.channels, background.channels)
        if turns { context.fill(area, [1, 1, 1], .difference) }
        context.fill(area, zip(high, low).map { $0 - $1 }, .multiply)
        context.fill(area, low, .plusLighter)
    }
}

private extension Int64 {
    var channels: [CGFloat] { [16, 8, 0].map { CGFloat((self >> $0) & 0xFF) / 255 } }
}

private extension CGContext {
    func fill(_ area: CGRect, _ color: [CGFloat], _ mode: CGBlendMode) {
        setBlendMode(mode)
        setFillColor(red: color[0], green: color[1], blue: color[2], alpha: 1)
        fill(area)
    }
}
