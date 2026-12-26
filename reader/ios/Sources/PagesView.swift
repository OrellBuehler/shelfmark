import UIKit

private let edge = 0.3
private let fling = 0.8
private let pull = 0.25
private let lift = 64.0
private let slop = 8.0
private let middle = 1_000_000.0
private let farthest = 500_000.0
private let nudge = 6.0
private let nook = 0.15
private let border = 0.08

private struct Sheet {
    let page: Page
    let place: Locator
    let image: UIImage
    let links: [CGRect]
    let marks: [(mark: Mark, areas: [Area])]
    let blocks: [Block]
    let spread: [Page]
    let part: Part?

    func touches(_ range: TextRange?) -> Bool {
        guard let range else { return false }
        return spread.contains { $0.touches(range) }
    }

    func suits(_ part: Part?) -> Bool {
        part == self.part || !touches(part?.range) && !touches(self.part?.range)
    }
}

private extension Page {
    func isSame(_ other: Page) -> Bool {
        section == other.section && index == other.index
    }

    func touches(_ range: TextRange) -> Bool {
        let (first, last) = (Int(start), max(Int(start), Int(end) - 1))
        return section == range.section && Int(range.start) <= last && max(Int(range.start), Int(range.end) - 1) >= first
    }
}

private struct Loaded {
    let pages: [Int: Page]
    let sheets: [Int: Sheet]
    let wanted: ClosedRange<Int>
    let scrolling: Scrolling
    let axis: ScrollDirection
    let top: Int
}

private struct Line {
    let range: TextRange
    let place: Locator
    let page: Page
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
    public var edgesForward = false
    public var onPage: (Page, Locator) -> Void = { _, _ in }
    public var onTap: () -> Void = {}
    public var onPull: () -> Void = {}
    public var onHit: (Hit) -> Void = { _ in }
    public private(set) var tapped = CGPoint.zero
    public var onMark: (Int, [CGRect]) -> Void = { _, _ in }
    public var onSelect: (Selection?) -> Void {
        get { selector.onSelect }
        set { selector.onSelect = newValue }
    }

    public var selectionColor: UInt32 {
        get { selector.color }
        set { selector.color = newValue }
    }

    public var onError: (Error) -> Void = { _ in }
    public var marks: [Mark] = [] {
        didSet { startOver() }
    }

    private let worker = DispatchQueue(label: "app.shelfmark.reader", qos: .userInitiated)
    private let row = UIView()
    private let scroller = UIScrollView()
    private(set) lazy var selector = TextSelector(self)
    private lazy var grab = UILongPressGestureRecognizer(target: self, action: #selector(grabbed))
    private lazy var drag = UIPanGestureRecognizer(target: self, action: #selector(dragged))
    private lazy var swipes: [UISwipeGestureRecognizer] = [UISwipeGestureRecognizer.Direction.left, .right, .up, .down].map { direction in
        let swipe = UISwipeGestureRecognizer(target: self, action: #selector(swiped))
        swipe.direction = direction
        return swipe
    }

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

    private(set) var scrolling = Scrolling.no
    private(set) var axis = ScrollDirection.down
    private var strip = Strip(length: 0)
    private var shift: Int?
    private var goal: Double?
    private var asked: Double?
    private var asking = false

    weak var narrator: Narrator?
    private var spoken: Part?
    private var color: UInt32 = 0
    private var wandered = false
    private var arrivals = 0

    var scrolls: Bool {
        scrolling != .no
    }

    private var scale: CGFloat {
        max(traitCollection.displayScale, 1)
    }

    private var margin: Int {
        marginOf(style, along: axis, scale)
    }

    private var ahead: Int {
        switch axis {
        case .down: direction
        case .left: -1
        case .right: 1
        }
    }

    override public init(frame: CGRect) {
        super.init(frame: frame)
        clipsToBounds = true
        addSubview(row)
        scroller.isHidden = true
        scroller.scrollsToTop = false
        scroller.showsVerticalScrollIndicator = false
        scroller.showsHorizontalScrollIndicator = false
        scroller.contentInsetAdjustmentBehavior = .never
        scroller.delegate = self
        addSubview(scroller)
        let tap = UITapGestureRecognizer(target: self, action: #selector(tapped(_:)))
        let press = UILongPressGestureRecognizer(target: self, action: #selector(pressed))
        grab.minimumPressDuration = 0
        for gesture in [tap, press, grab] {
            gesture.delegate = self
            addGestureRecognizer(gesture)
        }
        for gesture in [drag] + swipes {
            addGestureRecognizer(gesture)
        }
        use(.no, .down)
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
        wander { try $0.openLocator(locator: place) }
    }

    public func go(to href: String) {
        wander { try $0.openHref(href: href) }
    }

    public func turn(forward: Bool) {
        if scrolls { return scrollOn(forward: forward) }
        turn(to: target + (forward ? 1 : -1), byHand: true)
    }

    private func wander(to place: @escaping (EpubReader) throws -> Page?) {
        wandered = true
        startOver(moveTo: place)
    }

    private func arrive() {
        guard wandered else { return }
        wandered = false
        arrivals += 1
        narrator?.moved()
    }

    private func turn(to index: Int, byHand: Bool = false) {
        let next = min(max(index, first), last)
        guard next != target else { return }
        if byHand { selector.clear() }
        wandered = wandered || byHand
        target = next
        moved()
        settle(velocity: 0, animated: slides)
    }

    func speak(_ part: Part?, color: UInt32) {
        spoken = part
        self.color = color
        load()
        if let part { reach(section: part.range.section, offset: part.range.start) }
    }

    func follow(_ part: Part, share: Double) {
        let range = part.range
        let last = TextRange(section: range.section, start: max(range.start, range.end) - min(1, range.end), end: range.end)
        if !scrolls, sheets[target]?.touches(last) == true { return }
        let passed = Double(range.end - range.start) * min(max(share, 0), 1)
        reach(section: range.section, offset: range.start + UInt32(passed))
    }

    private func reach(section: UInt32, offset: UInt32) {
        let (scrolls, before) = (scrolls, arrivals)
        let known = scrolls ? pages : pages.filter { abs($0.key - target) < 2 }
        ask({ book -> (Page, Int?) in
            let page = try book.page(section: section, offset: offset)
            let near = known.first { _, other in
                page.isSame(other) || !scrolls && ((try? book.spread(page: other)) ?? []).contains(where: page.isSame)
            }
            return (page, near?.key)
        }, then: { page, index in
            guard !self.wandered, self.arrivals == before else { return }
            self.bring(page, at: index) { try $0.page(section: section, offset: offset) }
        })
    }

    private func bring(_ page: Page, at index: Int?, orStartAt place: @escaping (EpubReader) throws -> Page?) {
        guard drag.state != .changed, !scroller.isTracking, !selector.isActive else { return }
        guard !fresh, let index else { return startOver(moveTo: place) }
        guard scrolls else { return turn(to: index) }
        guard let top = strip.tops[index] else { return startOver(moveTo: place) }
        let y = Double(top + Int(page.at) - margin)
        guard !strip.shows(y, from: goal ?? offset, margin: margin) else { return }
        let (least, most) = strip.limits(first: first, last: last)
        let next = min(max(y, least), most)
        goal = slides ? next : nil
        scroll(to: next, animated: slides)
    }

    func shows(_ part: Part, answer: @escaping (Bool) -> Void) {
        guard scrolls else { return answer(sheets[target]?.touches(part.range) == true) }
        let range = part.range
        query({ book in
            try [range.start, max(range.start + 1, range.end) - 1].map { try book.page(section: range.section, offset: $0) }
        }, then: { found in
            let lines = (found ?? []).compactMap { page -> Double? in
                let index = self.pages.first { $0.value.isSame(page) }?.key
                return index.flatMap { self.strip.tops[$0] }.map { Double($0 + Int(page.at)) }
            }
            let bottom = self.offset + Double(self.strip.length)
            answer(lines.count == 2 && lines[0] < bottom && lines[1] >= self.offset)
        })
    }

    func firstPart(_ skip: Skip, answer: @escaping (Part?) -> Void) {
        guard let page = pages[target] else { return }
        let spot = scrolls ? strip.line(at: Double(margin), from: offset) : nil
        query({ book in
            let line = try spot.flatMap { try book.offsetNear(page: page, x: Float($0.x), y: Float($0.y)) }
            guard let line else { return try book.partOn(page: page, skip: skip) }
            return try book.partAt(section: line.section, offset: line.start, skip: skip)
        }, then: { answer($0 ?? nil) })
    }

    private func apply(_ style: Style) {
        self.style = style
        backgroundColor = UIColor(style.background)
    }

    public func clearSelection() {
        selector.clear()
    }

    private func startOver(moveTo: ((EpubReader) throws -> Page?)? = nil) {
        selector.clear()
        if let moveTo {
            anchor = moveTo
            shift = nil
        }
        generation += 1
        fresh = true
        loading = false
        asking = false
        load()
    }

    private func use(_ scrolling: Scrolling, _ axis: ScrollDirection) {
        self.scrolling = scrolling
        self.axis = axis
        row.isHidden = scrolls
        scroller.isHidden = !scrolls
        drag.isEnabled = !scrolls
        for swipe in swipes {
            swipe.isEnabled = scrolling == .chapter && (axis == .down) == [.left, .right].contains(swipe.direction)
        }
        scroller.contentSize = axis == .down
            ? CGSize(width: bounds.width, height: 2 * middle)
            : CGSize(width: 2 * middle, height: bounds.height)
    }

    private var offset: Double {
        switch axis {
        case .down: Double((scroller.contentOffset.y - middle) * scale)
        case .left: Double((middle - scroller.contentOffset.x) * scale)
        case .right: Double((scroller.contentOffset.x - middle) * scale)
        }
    }

    private func scroll(to offset: Double, animated: Bool) {
        let along = CGFloat(offset) / scale
        let point = switch axis {
        case .down: CGPoint(x: 0, y: middle + along)
        case .left: CGPoint(x: middle - along, y: 0)
        case .right: CGPoint(x: middle + along, y: 0)
        }
        scroller.setContentOffset(point, animated: animated)
    }

    private func limitScrolling(from least: Double, to most: Double) {
        let (low, high) = axis == .left ? (-most, -least) : (least, most)
        let room = axis == .down ? bounds.height : bounds.width
        let before = low.isFinite ? -(middle + CGFloat(low) / scale) : 0
        let after = high.isFinite ? CGFloat(high) / scale + room - middle : 0
        scroller.contentInset = axis == .down
            ? UIEdgeInsets(top: before, left: 0, bottom: after, right: 0)
            : UIEdgeInsets(top: 0, left: before, bottom: 0, right: after)
    }

    private func scrollOn(forward: Bool) {
        guard !fresh else { return }
        let (least, most) = strip.limits(first: first, last: last)
        guard forward ? offset < most - 1 : offset > least + 1 else {
            if scrolling == .chapter { turnChapter(forward: forward, fromStart: forward) }
            return
        }
        wandered = true
        let next = min(max(strip.turned(from: goal ?? offset, forward: forward), least), most)
        goal = slides ? next : nil
        scroll(to: next, animated: slides)
    }

    private func turnChapter(forward: Bool, fromStart: Bool = true) {
        guard let from = pages[target] else { return }
        ask({ book -> Page? in
            var page: Page? = forward ? from : try book.page(section: from.section, offset: 0)
            while let at = page, at.section == from.section {
                page = try forward ? book.nextPage(page: at) : book.previousPage(page: at)
            }
            return page
        }, then: { page in
            self.wander { try $0.page(section: page.section, offset: fromStart ? 0 : page.end) }
        })
    }

    private func scrolled() {
        guard scrolls, !fresh, let top = strip.index(at: offset + Double(margin)) else { return }
        if top != target {
            target = top
            findPlace()
        } else if rests {
            findPlace()
        }
        load()
        selector.settle()
    }

    private var rests: Bool {
        goal == nil && !scroller.isTracking && !scroller.isDecelerating
    }

    var isStill: Bool {
        !scrolls || goal == nil && !scroller.isDragging && !scroller.isDecelerating
    }

    private func findPlace() {
        let offset = offset
        guard !asking, !fresh, strip.isPlaced(offset + Double(margin), first: first, last: last) else { return }
        guard offset != asked else {
            if rests { arrive() }
            return
        }
        guard let reader, let page = pages[target], let spot = strip.line(at: Double(margin), from: offset) else { return }
        let current = generation
        asking = true
        worker.async {
            let line = try? {
                let range = try reader.offsetNear(page: page, x: Float(spot.x), y: Float(spot.y))
                    ?? TextRange(section: page.section, start: page.start, end: page.start)
                return try Line(
                    range: range,
                    place: reader.locator(range: range),
                    page: reader.page(section: range.section, offset: range.start)
                )
            }()
            DispatchQueue.main.async {
                guard current == self.generation else { return }
                self.asking = false
                self.asked = offset
                guard let line else { return }
                self.found(line, on: page, at: offset)
            }
        }
    }

    private func found(_ line: Line, on page: Page, at offset: Double) {
        let near = pages.first { $0.value.isSame(line.page) }
        shift = near.flatMap { strip.tops[$0.key] }.map { Int(offset.rounded()) - $0 - Int(line.page.at) }
        anchor = { try $0.page(section: line.range.section, offset: line.range.start) }
        onPage(page, line.place)
        guard rests else { return }
        if abs(offset) / Double(scale) > farthest {
            startOver()
        } else {
            findPlace()
            arrive()
        }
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
        guard !fresh, let sheet = sheets[target] else { return }
        arrive()
        guard sheet.page != reported else { return }
        reported = sheet.page
        describe(sheet)
        onPage(sheet.page, sheet.place)
    }

    private func load() {
        guard let reader, let style, let anchor, !loading, bounds.width > 0, bounds.height > 0 else { return }
        let restart = fresh
        let isReady = { (index: Int) in self.sheets[index]?.suits(self.spoken) == true }
        let order = [0, 1, -1, 2].map { target + $0 }
        let near = scrolls
            ? strip.missing(from: target, offset: offset, first: first, last: last, isLoaded: isReady)
            : order.first { $0 >= first && $0 <= last && !isReady($0) }
        guard let index = restart ? 0 : near else { return }
        let known = restart ? [:] : pages
        let current = generation
        let marks = marks
        let (part, color) = (spoken, color)
        let canvas = Canvas(size: bounds.size, scale: scale)
        let (before, shift) = ((scrolling, axis), shift)
        loading = true
        worker.async {
            let result = Result { () -> Loaded? in
                var found = known
                if restart {
                    reader.setScreen(screen: canvas.screen)
                    reader.setStyle(style: style)
                }
                if reader.speak(part: part, color: color), !restart { return nil }
                if restart {
                    found[0] = try anchor(reader) ?? reader.firstPage()
                }
                let (scrolling, axis) = restart ? (reader.scrolling(), reader.scrollDirection()) : before
                let inChapter = scrolling == .chapter
                let top = found[0].map { start(on: $0, shift, marginOf(style, along: axis, canvas.scale)) } ?? 0
                let wanted = try restart && scrolling != .no
                    ? visible(reader, &found, from: top, canvas.screen, along: axis, inChapter: inChapter)
                    : index ... index
                var sheets: [Int: Sheet] = [:]
                for index in wanted {
                    guard let page = try findPage(reader, &found, index, inChapter: inChapter) else { continue }
                    sheets[index] = try makeSheet(reader, page, marks, part, canvas)
                }
                return Loaded(pages: found, sheets: sheets, wanted: wanted, scrolling: scrolling, axis: axis, top: top)
            }
            DispatchQueue.main.async { self.finish(current, result) }
        }
    }

    private func finish(_ from: Int, _ result: Result<Loaded?, Error>) {
        guard from == generation else { return }
        loading = false
        let loaded: Loaded
        do {
            guard let found = try result.get() else { return startOver() }
            loaded = found
        } catch {
            onError(error)
            return
        }
        let restarted = fresh
        if restarted {
            drop { _ in true }
            first = Int.min
            last = Int.max
            target = 0
            reported = nil
            goal = nil
            asked = nil
            row.layer.removeAllAnimations()
            row.frame.origin.x = 0
            use(loaded.scrolling, loaded.axis)
        }
        pages = loaded.pages
        if loaded.wanted.upperBound > 0, pages[loaded.wanted.upperBound] == nil { last = pages.keys.max() ?? 0 }
        if loaded.wanted.lowerBound < 0, pages[loaded.wanted.lowerBound] == nil { first = pages.keys.min() ?? 0 }
        if scrolling == .chapter {
            if let start = pages.first(where: { $0.value.index == 0 }) { first = start.key }
            if let end = pages.first(where: { $0.value.index + 1 == $0.value.count }) { last = end.key }
        }
        if scrolls {
            if restarted {
                let room = axis == .down ? bounds.height : bounds.width
                strip = Strip(length: Int((room * scale).rounded(.down)), axis: axis)
            }
            strip.place(pages)
        }
        for (index, sheet) in loaded.sheets { show(sheet, at: index) }
        selector.refresh()
        if scrolls { return finishStrip(top: restarted ? loaded.top : nil) }
        fresh = false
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

    private func show(_ sheet: Sheet, at index: Int) {
        sheets[index] = sheet
        let view = UIImageView(image: sheet.image)
        view.frame = CGRect(origin: corner(of: index), size: sheet.image.size)
        container.addSubview(view)
        views.updateValue(view, forKey: index)?.removeFromSuperview()
    }

    var container: UIView {
        scrolls ? scroller : row
    }

    func inContainer(_ area: Area, on index: Int) -> CGRect {
        let corner = corner(of: index)
        return CGRect(area, scale: scale).offsetBy(dx: corner.x, dy: corner.y)
    }

    func fromContainer(_ area: CGRect) -> CGRect {
        convert(area, from: container)
    }

    private func corner(of index: Int) -> CGPoint {
        guard scrolls else { return CGPoint(x: x(of: index), y: 0) }
        let (top, bottom) = (strip.tops[index] ?? 0, strip.bottoms[index] ?? 0)
        return switch axis {
        case .down: CGPoint(x: 0, y: middle + CGFloat(top) / scale)
        case .left: CGPoint(x: middle + CGFloat(strip.length - bottom) / scale, y: 0)
        case .right: CGPoint(x: middle + CGFloat(top) / scale, y: 0)
        }
    }

    private func finishStrip(top: Int?) {
        let (least, most) = strip.limits(first: first, last: last)
        let now = top.map(Double.init) ?? offset
        fresh = true
        limitScrolling(from: least, to: most)
        if top != nil || !scroller.isTracking && (now < least || now > most) {
            scroll(to: min(max(now, least), most), animated: false)
        }
        fresh = false
        let offset = offset
        drop { !self.strip.isNear($0, offset: offset) }
        describeStrip()
        scrolled()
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
        let layer = row.layer.presentation() ?? row.layer
        return bounds.width > 0 ? -layer.frame.origin.x / bounds.width * Double(direction) : 0
    }

    private func settle(velocity: Double, animated: Bool) {
        let end = -x(of: target)
        guard animated else {
            row.layer.removeAllAnimations()
            row.frame.origin.x = end
            return
        }
        let distance = abs(end - row.frame.origin.x)
        UIView.animate(
            withDuration: 0.35,
            delay: 0,
            usingSpringWithDamping: 1,
            initialSpringVelocity: distance > 1 ? abs(velocity) / distance : 0,
            options: [.allowUserInteraction, .beginFromCurrentState]
        ) {
            self.row.frame.origin.x = end
        }
    }

    override public func layoutSubviews() {
        super.layoutSubviews()
        guard bounds.size != laidOut else { return }
        laidOut = bounds.size
        scroller.frame = bounds
        startOver()
    }

    @objc private func dragged(_ gesture: UIPanGestureRecognizer) {
        switch gesture.state {
        case .began:
            selector.clear()
            dragFrom = position
            row.layer.removeAllAnimations()
            fallthrough
        case .changed:
            let moved = dragFrom - gesture.translation(in: self).x / bounds.width * Double(direction)
            let back = min(dragFrom, Double(max(target - 1, first)))
            let forth = max(dragFrom, Double(min(target + 1, last)))
            row.frame.origin.x = -min(max(moved, back), forth) * bounds.width * Double(direction)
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
            wandered = wandered || step != 0
            moved()
            settle(velocity: speed, animated: true)
            let way = gesture.translation(in: self)
            if gesture.state == .ended, step == 0, -way.y > max(lift, 2 * abs(way.x)) { onPull() }
        default:
            break
        }
    }

    @objc private func swiped(_ gesture: UISwipeGestureRecognizer) {
        let forward = axis == .down ? (gesture.direction == .left) == (direction > 0) : gesture.direction == .up
        turnChapter(forward: forward)
    }

    @objc private func tapped(_ gesture: UITapGestureRecognizer) {
        tap(at: gesture.location(in: self))
    }

    private func mark(at point: CGPoint, on index: Int, within slop: CGFloat) -> (mark: Mark, areas: [Area])? {
        sheets[index]?.marks.last { $0.areas.contains { CGRect($0, scale: scale).insetBy(dx: -slop, dy: -slop).contains(point) } }
    }

    func tap(at point: CGPoint) {
        tapped = point
        if selector.tap(at: point) { return }
        let (index, inPage) = place(of: point)
        let marked = mark(at: inPage, on: index, within: 0) ?? mark(at: inPage, on: index, within: slop)
        if let sheet = sheets[index], sheet.links.contains(where: { $0.insetBy(dx: -slop, dy: -slop).contains(inPage) }) {
            let (x, y) = pixels(inPage)
            ask({ try $0.hit(page: sheet.page, x: x, y: y) }) { hit in
                if case let .page(page) = hit {
                    self.wander { _ in page }
                } else if case let .sound(part) = hit, let narrator = self.narrator {
                    narrator.toggle(part)
                } else {
                    self.onHit(hit)
                }
            }
        } else if let marked, let at = marks.lastIndex(of: marked.mark) {
            onMark(at, marked.areas.map { fromContainer(inContainer($0, on: index)) })
        } else if point.x < bounds.width * edge {
            turn(forward: edgesForward || ahead < 0)
        } else if point.x > bounds.width * (1 - edge) {
            turn(forward: edgesForward || ahead > 0)
        } else {
            onTap()
        }
    }

    @objc private func pressed(_ gesture: UILongPressGestureRecognizer) {
        let point = gesture.location(in: self)
        if gesture.state == .began { selector.press(at: point) } else { follow(gesture, to: point) }
    }

    @objc private func grabbed(_ gesture: UILongPressGestureRecognizer) {
        let point = gesture.location(in: self)
        if gesture.state == .began { selector.grab(at: point) } else { follow(gesture, to: point) }
    }

    private func follow(_ gesture: UIGestureRecognizer, to point: CGPoint) {
        if gesture.state == .changed { selector.move(to: point) } else { selector.letGo() }
    }

    func touched(_ point: CGPoint) -> (Page, Float, Float)? {
        let (index, inPage) = place(of: point)
        let (x, y) = pixels(inPage)
        return sheets[index].map { ($0.page, x, y) }
    }

    var shownPages: [Int: Page] {
        sheets.mapValues(\.page)
    }

    func way(at point: CGPoint) -> Int {
        let across = ahead > 0 ? point.x / bounds.width : 1 - point.x / bounds.width
        let along = point.y / bounds.height
        let shares = !scrolls ? [across, along] : axis == .down ? [along] : [across]
        let room = scrolls ? border : nook
        return shares.allSatisfy { $0 > 1 - room } ? 1 : shares.allSatisfy { $0 < room } ? -1 : 0
    }

    func push(forward: Bool, in section: UInt32) -> Bool {
        if !scrolls {
            let next = target + (forward ? 1 : -1)
            guard pages[next]?.section == section else { return false }
            turn(to: next)
            return true
        }
        let (least, most) = strip.limits(first: first, last: last)
        guard forward ? offset < most - 1 : offset > least + 1 else { return false }
        let step = nudge * Double(forward ? scale : -scale)
        scroll(to: min(max(offset + step, least), most), animated: false)
        return true
    }

    private func place(of point: CGPoint) -> (Int, CGPoint) {
        guard scrolls, let spot = strip.spot(x: point.x * scale, y: point.y * scale, from: offset) else { return (target, point) }
        return (spot.index, CGPoint(x: spot.x / scale, y: spot.y / scale))
    }

    private func pixels(_ point: CGPoint) -> (Float, Float) {
        (Float(point.x * scale), Float(point.y * scale))
    }

    private func ask<T>(_ question: @escaping (EpubReader) throws -> T?, then answer: @escaping (T) -> Void) {
        query(question) { found in
            if let found = found ?? nil { answer(found) }
        }
    }

    func query<T>(_ question: @escaping (EpubReader) throws -> T, then answer: @escaping (T?) -> Void) {
        guard let reader else { return }
        worker.async {
            let found = try? question(reader)
            DispatchQueue.main.async { withExtendedLifetime(self) { answer(found) } }
        }
    }

    private func describe(_ sheet: Sheet) {
        let elements = elements(of: sheet, in: self, at: .zero)
        elements.last?.accessibilityTraits.insert(.causesPageTurn)
        scroller.accessibilityElements = nil
        accessibilityElements = elements
    }

    private func describeStrip() {
        accessibilityElements = [scroller]
        let elements: [UIAccessibilityElement] = sheets.sorted { $0.key < $1.key }.flatMap { index, sheet in
            self.elements(of: sheet, in: scroller, at: corner(of: index))
        }
        scroller.accessibilityElements = elements
    }

    private func elements(of sheet: Sheet, in container: UIView, at corner: CGPoint) -> [UIAccessibilityElement] {
        sheet.blocks.map { block in
            let element = UIAccessibilityElement(accessibilityContainer: container)
            element.accessibilityLabel = block.text
            element.accessibilityTraits = .staticText
            element.accessibilityFrameInContainerSpace = CGRect(block.area, scale: scale).offsetBy(dx: corner.x, dy: corner.y)
            return element
        }
    }

    override public func accessibilityScroll(_ direction: UIAccessibilityScrollDirection) -> Bool {
        switch direction {
        case .left, .next: turn(forward: ahead > 0)
        case .right, .previous: turn(forward: ahead < 0)
        default: return false
        }
        return true
    }
}

extension PagesView: UIScrollViewDelegate {
    public func scrollViewDidScroll(_: UIScrollView) {
        scrolled()
    }

    public func scrollViewWillBeginDragging(_: UIScrollView) {
        goal = nil
        wandered = true
    }

    public func scrollViewDidEndDragging(_: UIScrollView, willDecelerate: Bool) {
        if !willDecelerate { DispatchQueue.main.async { self.scrolled() } }
    }

    public func scrollViewDidEndDecelerating(_: UIScrollView) {
        DispatchQueue.main.async { self.scrolled() }
    }

    public func scrollViewDidEndScrollingAnimation(_: UIScrollView) {
        goal = nil
        scrolled()
    }
}

extension PagesView: UIGestureRecognizerDelegate {
    public func gestureRecognizer(_ gesture: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        guard !scroller.isDecelerating else { return false }
        return gesture !== grab || selector.canGrab(at: touch.location(in: self))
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

private func marginOf(_ style: Style?, along axis: ScrollDirection, _ scale: CGFloat) -> Int {
    let margin = switch axis {
    case .down: style?.marginTop
    case .left: style?.marginRight
    case .right: style?.marginLeft
    }
    return Int((CGFloat(margin ?? 0) * scale).rounded())
}

private func start(on page: Page, _ shift: Int?, _ margin: Int) -> Int {
    let at = Int(page.at)
    if let shift { return at + shift }
    return page.index == 0 ? max(at - margin, 0) : at - margin
}

private func visible(
    _ reader: EpubReader,
    _ found: inout [Int: Page],
    from start: Int,
    _ screen: Screen,
    along axis: ScrollDirection,
    inChapter: Bool
) throws -> ClosedRange<Int> {
    let length = Int(axis == .down ? screen.height : screen.width)
    var top = start
    var (above, below) = (0, found[0]?.length(along: axis) ?? 0)
    var (from, to) = (0, 0)
    while below < top + length {
        to += 1
        if let page = try findPage(reader, &found, to, inChapter: inChapter) {
            below += page.length(along: axis)
        } else {
            top = below - length
        }
    }
    while above > top {
        from -= 1
        guard let page = try findPage(reader, &found, from, inChapter: inChapter) else { break }
        above -= page.length(along: axis)
    }
    return from ... to
}

private func findPage(_ reader: EpubReader, _ found: inout [Int: Page], _ index: Int, inChapter: Bool) throws -> Page? {
    guard var at = found.keys.min(by: { abs($0 - index) < abs($1 - index) }) else { return nil }
    while at != index, let page = found[at] {
        if inChapter, index > at ? page.index + 1 == page.count : page.index == 0 { return nil }
        guard let next = try index > at ? reader.nextPage(page: page) : reader.previousPage(page: page) else { return nil }
        at += index > at ? 1 : -1
        found[at] = next
    }
    return found[index]
}

private func makeSheet(_ reader: EpubReader, _ page: Page, _ marks: [Mark], _ part: Part?, _ canvas: Canvas) throws -> Sheet {
    let (width, height) = (Int(page.width), Int(page.height))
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
    let spread = try reader.spread(page: page)
    let touched = marks.filter { mark in spread.contains { $0.touches(mark.range) } }
    return try Sheet(
        page: page,
        place: reader.locator(range: TextRange(section: page.section, start: page.start, end: page.start)),
        image: image.preparingForDisplay() ?? image,
        links: reader.links(page: page).map { CGRect($0, scale: canvas.scale) },
        marks: touched.map { try (mark: $0, areas: reader.areas(page: page, range: $0.range)) },
        blocks: reader.blocks(page: page),
        spread: spread,
        part: part
    )
}
