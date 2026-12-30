import Combine
import Shared
import ShelfmarkReader
import SwiftUI
import UIKit

private let fontSize = 16.0
private let highest: CGFloat = 0.6
private let mostStrips = 20
private let foundColor: UInt32 = 0x80F5_B83D
private typealias Mark = ShelfmarkReader.Mark

@MainActor
final class RustEngine: NSObject, ObservableObject, @preconcurrency ReaderEngine {
    @Published private(set) var place: Place?
    @Published private(set) var selected: Selected?
    var onMark: (String) -> Void = { _ in }
    @Published private(set) var chapters: [Chapter]
    var controller: UIViewController { host }
    var onMiddleTap: () -> Void {
        get { host.pages.onTap }
        set { host.pages.onTap = newValue }
    }
    var onPull: () -> Void {
        get { host.pages.onPull }
        set { host.pages.onPull = newValue }
    }
    var onJump: () -> Void = {}
    @Published private(set) var showsNote = false

    private let reader: EpubReader
    private let host = PagesController()
    private var look: Look
    private var edges: UIEdgeInsets?
    private let sections: [SectionInfo]
    let isRightToLeft: Bool
    private var page: Page?
    private var ranges: [String: TextRange] = [:]
    private var drawn: [(id: String, mark: Mark)] = []
    private var asking: Task<Void, Never>?
    private var shown: Mark?
    private let at: Quote?
    private(set) lazy var aloud: ReadAloud? = ReadAloud(view: host.pages)

    init(path: String, place: Place?, at: Quote?, look: Look) throws {
        let (size, scale) = (UIScreen.main.bounds.size, UIScreen.main.scale)
        let screen = Screen(width: UInt32(size.width * scale), height: UInt32(size.height * scale), density: Float(scale))
        reader = try EpubReader.open(path: path, screen: screen, style: look.style(edges: .zero))
        let info = reader.info()
        sections = info.sections
        isRightToLeft = info.rightToLeft
        chapters = reader.contents().compactMap(\.chapter)
        self.place = at?.place ?? place
        self.at = at
        self.look = look
        super.init()
        host.pages.slides = look.slide
        host.pages.edgesForward = look.edgesForward
        host.pages.onPage = { [weak self] page, locator in
            self?.page = page
            self?.place = locator.place
            if let place = locator.place { self?.aloud?.onPlace(place) }
        }
        host.pages.onSelect = { [weak self] selection in self?.select(selection) }
        host.pages.onMark = { [weak self] index, _ in self?.open(index) }
        host.pages.onHit = { [weak self] hit in self?.show(hit) }
        host.onLayout = { [weak self] edges in self?.fit(edges) }
        measure()
    }

    private func measure() {
        let reader = reader
        Task { [weak self] in
            let found = await Task.detached { reader.measureContents() }.value
            self?.chapters = found.compactMap(\.chapter)
        }
    }

    func turn(forward: Bool) {
        host.pages.turn(forward: forward)
    }

    func goTo(place: Place) {
        host.pages.go(to: place.locator)
    }

    func goTo(chapter: Chapter) {
        host.pages.go(to: chapter.href)
    }

    func goTo(progress: Double) {
        host.pages.go(to: Locator(href: nil, totalProgress: progress))
    }

    func search(_ text: String) -> AsyncStream<[Found]> {
        let reader = reader
        return AsyncStream { found in
            let work = Task.detached {
                for section in reader.info().sections.indices where !Task.isCancelled {
                    let matches = (try? reader.search(section: UInt32(section), query: text)) ?? []
                    found.yield(matches.compactMap { reader.found($0) })
                }
                found.finish()
            }
            found.onTermination = { _ in work.cancel() }
        }
    }

    func show(_ found: Found) {
        guard let spot = found.spot as? Spot else { return }
        shown = Mark(range: spot.range, color: foundColor)
        paint()
        host.pages.go(to: spot.place)
    }

    func clearFound() {
        guard shown != nil else { return }
        shown = nil
        paint()
    }

    private func paint() {
        let marks = drawn.map { $0.mark }
        host.pages.marks = marks + [shown].compactMap { $0 }.filter { found in !marks.contains { $0.range == found.range } }
    }

    func clearSelection() {
        host.pages.clearSelection()
    }

    private func open(_ index: Int) {
        if index < drawn.count { onMark(drawn[index].id) } else { onMiddleTap() }
    }

    private func select(_ selection: ShelfmarkReader.Selection?) {
        asking?.cancel()
        guard let selection else {
            selected = nil
            return
        }
        let reader = reader
        let range = selection.range
        let old = drawn.filter { $0.mark.range.overlaps(range) }
        let all = old.map(\.mark.range) + [range]
        let joined = TextRange(section: range.section, start: all.map(\.start).min()!, end: all.map(\.end).max()!)
        let middle = selection.areas.map(\.midY).reduce(0, +) / CGFloat(max(selection.areas.count, 1))
        asking = Task {
            let found = await Task.detached { try? (reader.locator(range: range), reader.locator(range: joined)) }.value
            guard !Task.isCancelled, let found, let quote = found.0.quote, let whole = found.1.quote else { return }
            selected = Selected(quote: quote, whole: whole, over: old.map(\.id), isLow: middle > host.pages.bounds.midY)
        }
    }

    func pageEnd() async -> Place? {
        guard let page else { return nil }
        let reader = reader
        let end = TextRange(section: page.section, start: page.end, end: page.end)
        return await Task.detached { try? reader.locator(range: end) }.value?.place
    }

    func isInLastSection() -> Bool { page.map { Int($0.section) == sections.count - 1 } ?? false }

    func isFixed() -> Bool { page.map { sections[Int($0.section)].fixed } ?? true }

    func draw(_ marks: [Marking]) async {
        let reader = reader
        for mark in marks where !mark.isBookmark && ranges[mark.id] == nil {
            guard let place = mark.place else { continue }
            let quote = Quote(place: place, before: mark.before, text: mark.text, after: mark.after, chapter: nil).locator
            ranges[mark.id] = await Task.detached { reader.findLocator(locator: quote) }.value
        }
        drawn = marks.compactMap { mark -> (id: String, mark: Mark)? in
            guard let ink = mark.ink, let range = ranges[mark.id] else { return nil }
            return (id: mark.id, mark: Mark(range: range, color: UInt32(truncatingIfNeeded: ink.color) - 0x9900_0000))
        }
        paint()
    }

    func apply(look: Look) {
        self.look = look
        host.pages.slides = look.slide
        host.pages.edgesForward = look.edgesForward
        host.pages.restyle(look.style(edges: edges ?? .zero))
    }

    private func fit(_ next: UIEdgeInsets) {
        guard next != edges else { return }
        let opened = edges != nil
        edges = next
        if opened {
            apply(look: look)
        } else {
            host.pages.open(reader, style: look.style(edges: next), at: at?.locator ?? place?.locator)
            if let at { show(at) }
        }
    }

    private func show(_ quote: Quote) {
        guard !quote.text.isEmpty else { return }
        let (reader, quote) = (reader, quote.locator)
        Task {
            guard let range = await Task.detached(operation: { reader.findLocator(locator: quote) }).value else { return }
            shown = Mark(range: range, color: foundColor)
            paint()
        }
    }

    private func show(_ hit: Hit) {
        switch hit {
        case let .note(text, page, range): show(note: range, text: text, page: page)
        case let .web(address):
            let open = UIAlertAction(title: "Open in browser", style: .default) { _ in
                if let url = URL(string: address) { UIApplication.shared.open(url) }
            }
            tell(address, open)
        case let .page(page): follow(page)
        default: return
        }
    }

    private func tell(_ text: String, _ actions: UIAlertAction...) {
        let alert = UIAlertController(title: nil, message: text, preferredStyle: .alert)
        for action in actions + [UIAlertAction(title: "Close", style: .cancel)] { alert.addAction(action) }
        host.present(alert, animated: true)
    }

    private func show(note range: TextRange, text: String, page: Page?) {
        let (window, scale) = (host.view.bounds.size, UIScreen.main.scale)
        let size = CGSize(width: min(window.width - 40, 520), height: window.height * highest)
        let screen = Screen(width: UInt32(size.width * scale), height: UInt32(size.height * scale), density: Float(scale))
        var style = look.style(edges: .zero)
        style.justify = false
        style.background = UInt32(truncatingIfNeeded: look.paper.raised)
        (style.marginTop, style.marginRight, style.marginBottom, style.marginLeft) = (14, 18, 14, 18)
        let (reader, inset) = (reader, style)
        Task {
            guard let note = await Task.detached(operation: { reader.draw(range, screen, inset) }).value else { return tell(text) }
            let open = page.map { page -> () -> Void in
                return { [weak self] in self?.leaveNote { $0.follow(page) } }
            }
            let onHit = { [weak self] (hit: Hit) -> Void in self?.leaveNote { $0.show(hit) } }
            let view = NoteView(note: note, text: text, look: look, onHit: onHit, onPage: open)
            let height = note.height + (open == nil ? 0 : NoteView.button + 1)
            let controller = UIHostingController(rootView: view.onDisappear { [weak self] in self?.showsNote = false })
            controller.modalPresentationStyle = .popover
            controller.preferredContentSize = CGSize(width: size.width, height: min(height, size.height))
            let popover = controller.popoverPresentationController
            popover?.sourceView = host.pages
            popover?.sourceRect = CGRect(origin: host.pages.tapped, size: .zero).insetBy(dx: -8, dy: -14)
            popover?.permittedArrowDirections = [.up, .down]
            popover?.backgroundColor = UIColor(argb: look.paper.raised)
            popover?.delegate = host
            showsNote = true
            host.present(controller, animated: true)
        }
    }

    private func leaveNote(_ next: @escaping (RustEngine) -> Void) {
        host.dismiss(animated: true) { [weak self] in
            if let self { next(self) }
        }
    }

    private func follow(_ to: Page) {
        if let page, page.section == to.section, to.start == page.start || (page.start ..< page.end).contains(to.start) { return }
        onJump()
        let reader = reader
        let start = TextRange(section: to.section, start: to.start, end: to.start)
        Task {
            if let place = await Task.detached(operation: { try? reader.locator(range: start) }).value { host.pages.go(to: place) }
        }
    }

    func leaves() -> Leaves {
        let (size, scale) = (host.view.bounds.size, UIScreen.main.scale)
        let screen = Screen(width: UInt32(size.width * scale), height: UInt32(size.height * scale), density: Float(scale))
        let scrolls = reader.scrolling() != .no
        let pages = scrolls ? reader.another(screen: screen, style: look.style(edges: edges ?? .zero, scroll: false)) : reader
        return { [weak self] progress in
            let place = progress.map { Locator(href: nil, totalProgress: $0) } ?? (scrolls ? self?.place?.locator : nil)
            let page = self?.page
            return await self?.leaf(of: pages) {
                if let place { return try? pages.openLocator(locator: place) }
                return page
            }
        }
    }

    private func leaf(of pages: EpubReader, _ find: @escaping @Sendable () -> Page?) async -> Leaf? {
        let found = await Task.detached { () -> (page: Page, locator: Locator)? in
            guard
                let page = find(),
                let first = (try? pages.spread(page: page))?.first,
                let locator = try? pages.locator(range: TextRange(section: first.section, start: first.start, end: first.start))
            else { return nil }
            return (page: first, locator: locator)
        }.value
        guard let found, let place = found.locator.place else { return nil }
        let page = found.page
        return Leaf(id: "\(page.section)/\(page.index)", place: place) { [weak self] forward in
            await self?.leaf(of: pages) { try? forward ? pages.nextPage(page: page) : pages.previousPage(page: page) }
        } picture: { [weak self] size in
            let marks = self?.host.pages.marks ?? []
            let width = min(UInt32(size.width * UIScreen.main.scale), page.width)
            return await Task.detached {
                (try? pages.preview(page: page, marks: marks, width: width)).flatMap { UIImage(pixels: $0, width: Int(width)) }
            }.value
        }
    }
}

private final class PagesController: UIViewController {
    let pages = ShelfmarkReader.PagesView(frame: .zero)
    var onLayout: (UIEdgeInsets) -> Void = { _ in }

    override func loadView() {
        view = pages
    }

    override func viewSafeAreaInsetsDidChange() {
        super.viewSafeAreaInsetsDidChange()
        view.setNeedsLayout()
    }

    override func viewDidLayoutSubviews() {
        super.viewDidLayoutSubviews()
        onLayout(view.safeAreaInsets)
    }
}

extension PagesController: UIPopoverPresentationControllerDelegate {
    func adaptivePresentationStyle(for _: UIPresentationController, traitCollection _: UITraitCollection) -> UIModalPresentationStyle { .none }
}

private struct Spot {
    let range: TextRange
    let place: Locator
}

private extension ContentsEntry {
    var chapter: Chapter? {
        href.map { Chapter(title: title, href: $0, level: Int32(level), start: progress.map { KotlinDouble(value: $0) }) }
    }
}

private extension EpubReader {
    func draw(_ range: TextRange, _ screen: Screen, _ style: Style) -> DrawnNote? {
        guard let note = openNote(range: range, screen: screen, style: style) else { return nil }
        var strips: [(page: Page, picture: UIImage)] = []
        var next = try? note.firstPage()
        while let page = next, strips.count < mostStrips, let pixels = try? note.render(page: page, marks: []),
              let picture = UIImage(pixels: pixels, width: Int(page.width), scale: CGFloat(screen.density)) {
            strips.append((page, picture))
            next = try? note.nextPage(page: page)
        }
        return strips.isEmpty ? nil : DrawnNote(reader: note, strips: strips)
    }

    func found(_ match: ShelfmarkReader.Match) -> Found? {
        guard let place = try? locator(range: match.range) else { return nil }
        let snippet = Snippet(before: match.before, text: match.text, after: match.after)
        return Found(
            chapter: place.title,
            before: snippet.before,
            text: snippet.text,
            after: snippet.after,
            progress: place.totalProgress ?? 0,
            spot: Spot(range: match.range, place: place)
        )
    }
}

extension Look {
    func style(edges: UIEdgeInsets, scroll: Bool? = nil) -> Style {
        let sides = Float(max(edges.left, edges.right)) + Float(margins.points)
        return Style(
            fontSize: Float(fontSize * size),
            fontFamily: font == .book ? nil : font == .serif ? "serif" : "sans-serif",
            lineHeight: lines.height?.floatValue,
            letterSpacing: Float(letters.letters),
            wordSpacing: Float(words.words),
            paragraphSpacing: paragraphs.gap?.floatValue,
            justify: align == .book ? nil : align == .justify,
            hyphenate: hyphenate,
            marginTop: Float(max(edges.top, 20)) + 16,
            marginRight: sides,
            marginBottom: Float(bottom(edge: edges.bottom)),
            marginLeft: sides,
            background: UInt32(truncatingIfNeeded: paper.background),
            ink: UInt32(truncatingIfNeeded: paper.ink),
            link: UInt32(truncatingIfNeeded: (paper.isDark ? Theme.spruce.dark : Theme.spruce.light).accent),
            bookColors: paper == .light,
            scroll: scroll ?? (self.scroll ? true : nil)
        )
    }
}

private extension TextRange {
    func overlaps(_ other: TextRange) -> Bool { section == other.section && start < other.end && end > other.start }
}

private extension Locator {
    var place: Place? {
        href.map {
            Place(
                href: $0.addingPercentEncoding(withAllowedCharacters: .urlPathAllowed) ?? $0,
                progression: progress ?? 0,
                totalProgression: totalProgress ?? 0
            )
        }
    }

    var quote: Quote? {
        place.map { Quote(place: $0, before: textBefore ?? "", text: text ?? "", after: textAfter ?? "", chapter: title) }
    }
}

private extension Quote {
    var locator: Locator {
        Locator(
            href: place.href,
            progress: place.progression,
            totalProgress: place.totalProgression,
            textBefore: before,
            text: text,
            textAfter: after
        )
    }
}

private extension Place {
    var locator: Locator {
        Locator(href: href, progress: progression, totalProgress: totalProgression)
    }
}
