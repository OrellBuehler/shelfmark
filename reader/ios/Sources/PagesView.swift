import UIKit

private let edge = 0.3
private let fling = 0.8
private let pull = 0.25
private let linkSlop = 8.0

private struct Sheet {
    let page: Page
    let place: Locator
    let image: UIImage
    let links: [CGRect]
    let blocks: [Block]
}

private struct Loaded {
    let pages: [Int: Page]
    let index: Int
    let sheet: Sheet?
}

private struct Canvas {
    let size: CGSize
    let scale: CGFloat

    var screen: Screen {
        Screen(width: UInt32(size.width * scale), height: UInt32(size.height * scale), density: Float(scale))
    }
}

@MainActor
public final class PagesView: UIView {
    public var slides = true
    public var onPage: (Page, Locator) -> Void = { _, _ in }
    public var onTap: () -> Void = {}
    public var onHit: (Hit) -> Void = { _ in }
    public var onWord: (TextRange) -> Void = { _ in }
    public var onError: (Error) -> Void = { _ in }
    public var marks: [Mark] = [] {
        didSet { startOver() }
    }

    private let worker = DispatchQueue(label: "app.shelfmark.reader", qos: .userInitiated)
    private let strip = UIView()
    private var reader: EpubReader?
    private var style: Style?
    private var direction = 1
    private var anchor: ((EpubReader) throws -> Page?)?

    private var pages: [Int: Page] = [:]
    private var sheets: [Int: Sheet] = [:]
    private var views: [Int: UIImageView] = [:]
    private var generation = 0
    private var fresh = false
    private var loading = false
    private var first = Int.min
    private var last = Int.max
    private(set) var target = 0
    private var reported: Page?
    private var dragFrom = 0.0
    private var laidOut = CGSize.zero

    override public init(frame: CGRect) {
        super.init(frame: frame)
        clipsToBounds = true
        addSubview(strip)
        addGestureRecognizer(UITapGestureRecognizer(target: self, action: #selector(tapped)))
        addGestureRecognizer(UIPanGestureRecognizer(target: self, action: #selector(dragged)))
        addGestureRecognizer(UILongPressGestureRecognizer(target: self, action: #selector(pressed)))
    }

    @available(*, unavailable)
    required init?(coder _: NSCoder) {
        fatalError("PagesView has no storyboard")
    }

    public func open(_ reader: EpubReader, style: Style, at place: Locator? = nil) {
        self.reader = reader
        direction = reader.info().rightToLeft ? -1 : 1
        apply(style)
        startOver { book in
            if let place, let page = try book.openLocator(locator: place) { return page }
            return try book.firstPage()
        }
    }

    public func restyle(_ style: Style) {
        apply(style)
        startOver()
    }

    public func go(to place: Locator) {
        startOver { try $0.openLocator(locator: place) }
    }

    public func go(to href: String) {
        startOver { try $0.openHref(href: href) }
    }

    public func turn(forward: Bool) {
        let next = min(max(target + (forward ? 1 : -1), first), last)
        guard next != target else { return }
        target = next
        moved()
        settle(velocity: 0, animated: slides)
    }

    private func apply(_ style: Style) {
        self.style = style
        let color = style.background
        backgroundColor = UIColor(
            red: CGFloat(color >> 16 & 0xFF) / 255,
            green: CGFloat(color >> 8 & 0xFF) / 255,
            blue: CGFloat(color & 0xFF) / 255,
            alpha: 1
        )
    }

    private func startOver(moveTo: ((EpubReader) throws -> Page?)? = nil) {
        anchor = moveTo ?? anchor
        generation += 1
        fresh = true
        loading = false
        load()
    }

    private func keepPlace() {
        guard let page = pages[target] else { return }
        anchor = { try $0.page(section: page.section, offset: page.start) }
    }

    private func moved() {
        keepPlace()
        if fresh {
            generation += 1
            loading = false
        }
        report()
        load()
    }

    private func report() {
        guard !fresh, let sheet = sheets[target], sheet.page != reported else { return }
        reported = sheet.page
        describe(sheet)
        onPage(sheet.page, sheet.place)
    }

    private func load() {
        guard let reader, let style, let anchor, !loading, bounds.width > 0, bounds.height > 0 else { return }
        let restart = fresh
        let order = [0, 1, -1, 2].map { target + $0 }
        guard let index = restart ? 0 : order.first(where: { $0 >= first && $0 <= last && sheets[$0] == nil }) else { return }
        let known = restart ? [:] : pages
        let current = generation
        let marks = marks
        let canvas = Canvas(size: bounds.size, scale: max(traitCollection.displayScale, 1))
        loading = true
        worker.async {
            let result = Result {
                var found = known
                if restart {
                    reader.setScreen(screen: canvas.screen)
                    reader.setStyle(style: style)
                    found[0] = try anchor(reader) ?? reader.firstPage()
                }
                let page = try findPage(reader, &found, index)
                return try Loaded(pages: found, index: index, sheet: page.map { try makeSheet(reader, $0, marks, canvas) })
            }
            DispatchQueue.main.async { self.finish(current, result) }
        }
    }

    private func finish(_ from: Int, _ result: Result<Loaded, Error>) {
        guard from == generation else { return }
        loading = false
        let loaded: Loaded
        do {
            loaded = try result.get()
        } catch {
            onError(error)
            return
        }
        if fresh {
            fresh = false
            drop { _ in true }
            first = Int.min
            last = Int.max
            target = 0
            reported = nil
            strip.layer.removeAllAnimations()
            strip.frame.origin.x = 0
        }
        pages = loaded.pages
        if let sheet = loaded.sheet {
            sheets[loaded.index] = sheet
            let view = UIImageView(image: sheet.image)
            view.frame = CGRect(origin: CGPoint(x: x(of: loaded.index), y: 0), size: bounds.size)
            strip.addSubview(view)
            views[loaded.index] = view
        } else if loaded.index > 0 {
            last = loaded.pages.keys.max() ?? 0
        } else {
            first = loaded.pages.keys.min() ?? 0
        }
        if target < first || target > last {
            target = min(max(target, first), last)
            settle(velocity: 0, animated: true)
        }
        let shown = Int(position.rounded())
        drop { abs($0 - self.target) > 2 && abs($0 - shown) > 2 }
        if target != 0 { keepPlace() }
        report()
        load()
    }

    private func drop(_ unwanted: (Int) -> Bool) {
        for index in sheets.keys.filter(unwanted) {
            sheets[index] = nil
            views.removeValue(forKey: index)?.removeFromSuperview()
        }
    }

    private func x(of index: Int) -> CGFloat {
        CGFloat(index * direction) * bounds.width
    }

    private var position: Double {
        let layer = strip.layer.presentation() ?? strip.layer
        return bounds.width > 0 ? -layer.frame.origin.x / bounds.width * Double(direction) : 0
    }

    private func settle(velocity: Double, animated: Bool) {
        let end = -x(of: target)
        guard animated else {
            strip.layer.removeAllAnimations()
            strip.frame.origin.x = end
            return
        }
        let distance = abs(end - strip.frame.origin.x)
        UIView.animate(
            withDuration: 0.35,
            delay: 0,
            usingSpringWithDamping: 1,
            initialSpringVelocity: distance > 1 ? abs(velocity) / distance : 0,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            self.strip.frame.origin.x = end
        }
    }

    override public func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.size != laidOut else { return }
        laidOut = bounds.size
        startOver()
    }

    @objc private func dragged(_ gesture: UIPanGestureRecognizer) {
        switch gesture.state {
        case .began:
            dragFrom = position
            strip.layer.removeAllAnimations()
            fallthrough
        case .changed:
            let moved = dragFrom - gesture.translation(in: self).x / bounds.width * Double(direction)
            let back = min(dragFrom, Double(max(target - 1, first)))
            let forth = max(dragFrom, Double(min(target + 1, last)))
            strip.frame.origin.x = -min(max(moved, back), forth) * bounds.width * Double(direction)
        case .ended, .cancelled, .failed:
            let speed = gesture.velocity(in: self).x
            let turning = -speed / bounds.width * Double(direction)
            let pulled = position - dragFrom
            var step = 0
            if pulled > 0 && turning > fling || pulled > pull && turning > -fling {
                step = 1
            } else if pulled < 0 && turning < -fling || pulled < -pull && turning < fling {
                step = -1
            }
            target = min(max(target + step, first), last)
            moved()
            settle(velocity: speed, animated: true)
        default:
            break
        }
    }

    @objc private func tapped(_ gesture: UITapGestureRecognizer) {
        tap(at: gesture.location(in: self))
    }

    func tap(at point: CGPoint) {
        if let sheet = sheets[target], sheet.links.contains(where: { $0.insetBy(dx: -linkSlop, dy: -linkSlop).contains(point) }) {
            let (x, y) = pixels(point)
            ask({ try $0.hit(page: sheet.page, x: x, y: y) }) { hit in
                if case let .page(page) = hit {
                    self.startOver { _ in page }
                } else {
                    self.onHit(hit)
                }
            }
        } else if point.x < bounds.width * edge {
            turn(forward: direction < 0)
        } else if point.x > bounds.width * (1 - edge) {
            turn(forward: direction > 0)
        } else {
            onTap()
        }
    }

    @objc private func pressed(_ gesture: UILongPressGestureRecognizer) {
        guard gesture.state == .began, let page = sheets[target]?.page else { return }
        let (x, y) = pixels(gesture.location(in: self))
        ask({ try $0.word(page: page, x: x, y: y) }, then: onWord)
    }

    private func pixels(_ point: CGPoint) -> (Float, Float) {
        let scale = max(traitCollection.displayScale, 1)
        return (Float(point.x * scale), Float(point.y * scale))
    }

    private func ask<T>(_ question: @escaping (EpubReader) throws -> T?, then answer: @escaping (T) -> Void) {
        guard let reader else { return }
        worker.async {
            guard let found = try? question(reader) else { return }
            DispatchQueue.main.async { answer(found) }
        }
    }

    private func describe(_ sheet: Sheet) {
        let scale = max(traitCollection.displayScale, 1)
        let elements = sheet.blocks.map { block in
            let element = UIAccessibilityElement(accessibilityContainer: self)
            element.accessibilityLabel = block.text
            element.accessibilityTraits = .staticText
            element.accessibilityFrameInContainerSpace = CGRect(block.area, scale: scale)
            return element
        }
        elements.last?.accessibilityTraits.insert(.causesPageTurn)
        accessibilityElements = elements
    }

    override public func accessibilityScroll(_ direction: UIAccessibilityScrollDirection) -> Bool {
        switch direction {
        case .left, .next: turn(forward: self.direction > 0)
        case .right, .previous: turn(forward: self.direction < 0)
        default: return false
        }
        return true
    }
}

private extension CGRect {
    init(_ area: Area, scale: CGFloat) {
        self.init(
            x: CGFloat(area.x) / scale,
            y: CGFloat(area.y) / scale,
            width: CGFloat(area.width) / scale,
            height: CGFloat(area.height) / scale
        )
    }
}

private func findPage(_ reader: EpubReader, _ found: inout [Int: Page], _ index: Int) throws -> Page? {
    guard var at = found.keys.min(by: { abs($0 - index) < abs($1 - index) }) else { return nil }
    while at != index, let page = found[at] {
        guard let next = try index > at ? reader.nextPage(page: page) : reader.previousPage(page: page) else { return nil }
        at += index > at ? 1 : -1
        found[at] = next
    }
    return found[index]
}

private func makeSheet(_ reader: EpubReader, _ page: Page, _ marks: [Mark], _ canvas: Canvas) throws -> Sheet {
    let screen = canvas.screen
    let (width, height) = (Int(screen.width), Int(screen.height))
    let size = width * height * 4
    let memory = UnsafeMutableRawPointer.allocate(byteCount: size, alignment: 16)
    do {
        try reader.renderInto(page: page, marks: marks, address: UInt64(UInt(bitPattern: memory)), length: UInt64(size))
    } catch {
        memory.deallocate()
        throw error
    }
    guard
        let provider = CGDataProvider(dataInfo: nil, data: memory, size: size, releaseData: { _, data, _ in data.deallocate() }),
        let space = CGColorSpace(name: CGColorSpace.sRGB),
        let picture = CGImage(
            width: width,
            height: height,
            bitsPerComponent: 8,
            bitsPerPixel: 32,
            bytesPerRow: width * 4,
            space: space,
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
            provider: provider,
            decode: nil,
            shouldInterpolate: false,
            intent: .defaultIntent
        )
    else { throw CocoaError(.coderInvalidValue) }
    let image = UIImage(cgImage: picture, scale: canvas.scale, orientation: .up)
    return try Sheet(
        page: page,
        place: reader.locator(range: TextRange(section: page.section, start: page.start, end: page.start)),
        image: image.preparingForDisplay() ?? image,
        links: reader.links(page: page).map { CGRect($0, scale: canvas.scale) },
        blocks: reader.blocks(page: page)
    )
}
