import Combine
import Shared
import ShelfmarkReader
import UIKit

private let fontSize = 16.0

@MainActor
final class RustEngine: NSObject, ObservableObject, @preconcurrency ReaderEngine {
    @Published private(set) var place: Place?
    @Published private(set) var chapters: [Chapter]
    var controller: UIViewController { host }
    var onMiddleTap: () -> Void {
        get { host.pages.onTap }
        set { host.pages.onTap = newValue }
    }

    private let reader: EpubReader
    private let host = PagesController()
    private var look: Look
    private var edges: UIEdgeInsets?

    init(path: String, place: Place?, look: Look) throws {
        let (size, scale) = (UIScreen.main.bounds.size, UIScreen.main.scale)
        let screen = Screen(width: UInt32(size.width * scale), height: UInt32(size.height * scale), density: Float(scale))
        reader = try EpubReader.open(path: path, screen: screen, style: look.style(edges: .zero))
        chapters = reader.contents().compactMap(\.chapter)
        self.place = place
        self.look = look
        super.init()
        host.pages.slides = look.slide
        host.pages.onPage = { [weak self] _, locator in self?.place = locator.place }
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
        host.pages.marks = [Mark(range: spot.range, color: 0x80F5_B83D)]
        host.pages.go(to: spot.place)
    }

    func clearFound() {
        if !host.pages.marks.isEmpty { host.pages.marks = [] }
    }

    func apply(look: Look) {
        self.look = look
        host.pages.slides = look.slide
        host.pages.restyle(look.style(edges: edges ?? .zero))
    }

    private func fit(_ next: UIEdgeInsets) {
        guard next != edges else { return }
        let opened = edges != nil
        edges = next
        if opened {
            apply(look: look)
        } else {
            host.pages.open(reader, style: look.style(edges: next), at: place?.locator)
        }
    }

    private func show(_ hit: Hit) {
        let alert: UIAlertController
        switch hit {
        case let .note(text, _):
            alert = UIAlertController(title: nil, message: text, preferredStyle: .alert)
        case let .web(address):
            alert = UIAlertController(title: nil, message: address, preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: "Open in browser", style: .default) { _ in
                if let url = URL(string: address) { UIApplication.shared.open(url) }
            })
        default:
            return
        }
        alert.addAction(UIAlertAction(title: "Close", style: .cancel))
        host.present(alert, animated: true)
    }
}

private final class PagesController: UIViewController {
    let pages = PagesView(frame: .zero)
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
    func found(_ match: Match) -> Found? {
        guard let place = try? locator(range: match.range) else { return nil }
        let snippet = Snippet(before: match.before, after: match.after)
        return Found(
            chapter: place.title,
            before: snippet.before,
            text: match.text,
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
            justify: align == .book ? nil : align == .justify,
            marginTop: Float(max(edges.top, 20)) + 16,
            marginRight: sides,
            marginBottom: Float(edges.bottom) + 16,
            marginLeft: sides,
            background: UInt32(truncatingIfNeeded: paper.background),
            ink: UInt32(truncatingIfNeeded: paper.ink),
            link: UInt32(truncatingIfNeeded: (paper == .dark ? Palette.dark : Palette.light).accent),
            bookColors: paper == .light,
            scroll: scroll
        )
    }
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
}

private extension Place {
    var locator: Locator {
        Locator(href: href, progress: progression, totalProgress: totalProgression)
    }
}
