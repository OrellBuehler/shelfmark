import Combine
import ReadiumNavigator
import ReadiumShared
import Shared
import UIKit

private let edge = 0.3
private let spotScript = """
[...document.querySelectorAll("head > style")].some(style => style.textContent.includes("--decoration-z-index"))
    ? {
        href: readium.link.href,
        x: Math.min(Math.abs(window.scrollX), document.scrollingElement.scrollWidth - window.innerWidth)
    }
    : null
"""

private struct Spot {
    let href: String
    let x: Double
}

@MainActor
final class ReadiumEngine: NSObject, ObservableObject, @preconcurrency ReaderEngine {
    @Published private(set) var place: Place?
    @Published private(set) var chapters: [Chapter] = []
    let navigator: EPUBNavigatorViewController
    var onMiddleTap: () -> Void = {}
    private let publication: Publication
    private var links: [ReadiumShared.Link] = []
    private var slide: Bool
    private var turns = 0
    private var target: Locator?
    private var moving = false
    private var spot: Spot?
    private var answer: Spot?
    private var question = 0

    init(publication: Publication, place: Place?, look: Look) throws {
        self.publication = publication
        self.place = place
        slide = look.slide
        navigator = try EPUBNavigatorViewController(
            publication: publication,
            initialLocation: place?.locator,
            config: .init(preferences: look.preferences)
        )
        super.init()
        navigator.delegate = self
        navigator.addObserver(.tap { [weak self] event in
            self?.tapped(at: event.location)
            return true
        })
        Task {
            let contents = await (try? publication.tableOfContents().get()) ?? []
            let entries = contents.flatMap { $0.flattened(level: 0) }
            let positions = await (try? publication.positionsByReadingOrder().get()) ?? []
            let starts = positions.compactMap(\.first).reduce(into: [String: Double]()) { starts, position in
                starts[position.href.string.withoutFragment] = position.locations.totalProgression
            }
            links = entries.map(\.link)
            chapters = entries.map { entry in
                let start = starts[entry.link.href.withoutFragment].map { KotlinDouble(value: $0) }
                return Chapter(title: entry.link.title ?? "", href: entry.link.href, level: entry.level, start: start)
            }
        }
    }

    func turn(forward: Bool) {
        turns += forward ? 1 : -1
        move()
    }

    func goTo(place: Place) {
        target = place.locator
        move()
    }

    func goTo(chapter: Chapter) {
        guard let index = chapters.firstIndex(of: chapter) else { return }
        Task {
            target = await publication.locate(links[index])
            move()
        }
    }

    func goTo(progress: Double) {
        Task {
            target = await publication.locate(progression: progress)
            move()
        }
    }

    func search(_ text: String) -> AsyncStream<[Found]> {
        AsyncStream { found in
            let work = Task {
                defer { found.finish() }
                guard case let .success(results) = await publication.search(query: text) else { return }
                while !Task.isCancelled, case let .success(page?) = await results.next() {
                    found.yield(page.locators.map(\.found))
                }
            }
            found.onTermination = { _ in work.cancel() }
        }
    }

    func show(_ found: Found) {
        guard let locator = found.spot as? Locator else { return }
        navigator.apply(decorations: [Decoration(id: "found", locator: locator, style: .highlight(tint: .systemYellow))], in: "found")
        target = locator
        move()
    }

    func clearFound() {
        navigator.apply(decorations: [], in: "found")
    }

    private func move() {
        guard !moving else { return }
        moving = true
        spot = nil
        Task {
            var misses = 0
            while target != nil || turns != 0, misses < 120 {
                if await step() {
                    misses = 0
                } else {
                    misses += 1
                    try? await Task.sleep(for: .milliseconds(25))
                }
            }
            target = nil
            turns = 0
            moving = false
        }
    }

    private func step() async -> Bool {
        if let target {
            turns = 0
            guard await navigator.go(to: target) else { return false }
            spot = await currentSpot()
            if self.target == target { self.target = nil }
            if let total = target.locations.totalProgression {
                place = Place(
                    href: target.href.string,
                    progression: target.locations.progression ?? 0,
                    totalProgression: total
                )
            }
            return true
        }
        let turn = turns.signum()
        let options = NavigatorGoOptions(animated: slide && abs(turns) == 1)
        guard await (turn > 0 ? navigator.goForward(options: options) : navigator.goBackward(options: options)) else { return false }
        let before = spot
        for _ in 0 ..< 6 {
            spot = await currentSpot()
            if hasMoved(from: before, by: turn) {
                turns -= turn
                return true
            }
            try? await Task.sleep(for: .milliseconds(50))
        }
        spot = before
        return false
    }

    private func hasMoved(from before: Spot?, by turn: Int) -> Bool {
        guard let before, let spot, spot.href == before.href else { return true }
        return (spot.x - before.x) * Double(turn) > 1
    }

    private func currentSpot() async -> Spot? {
        guard publication.metadata.layout != .fixed else { return nil }
        question += 1
        answer = nil
        let asked = question
        for tick in 0 ..< 3000 where answer == nil {
            if tick % 5 == 0 {
                Task {
                    let result = await navigator.evaluateJavaScript(spotScript)
                    guard asked == question, case let .success(value) = result, let found = value as? [String: Any] else { return }
                    guard let href = found["href"] as? String, let x = found["x"] as? Double else { return }
                    answer = Spot(href: href, x: x)
                }
            }
            try? await Task.sleep(for: .milliseconds(10))
        }
        return answer
    }

    func apply(look: Look) {
        slide = look.slide
        navigator.submitPreferences(look.preferences)
    }

    private func tapped(at point: CGPoint) {
        let width = navigator.view.bounds.width
        let forwardIsRight = navigator.settings.readingProgression == .ltr
        if point.x < width * edge {
            turn(forward: !forwardIsRight)
        } else if point.x > width * (1 - edge) {
            turn(forward: forwardIsRight)
        } else {
            onMiddleTap()
        }
    }
}

extension ReadiumEngine: EPUBNavigatorDelegate {
    func navigator(_: Navigator, locationDidChange locator: Locator) {
        place = Place(
            href: locator.href.string,
            progression: locator.locations.progression ?? 0,
            totalProgression: locator.locations.totalProgression ?? 0
        )
    }

    func navigator(_: Navigator, presentError _: NavigatorError) {}

    func navigator(
        _: Navigator,
        shouldNavigateToNoteAt _: ReadiumShared.Link,
        content: String,
        referrer _: String?
    ) -> Bool {
        let text = Shared.Note(html: content).text
        guard !text.isEmpty else { return true }
        let alert = UIAlertController(title: nil, message: text, preferredStyle: .alert)
        alert.addAction(UIAlertAction(title: "Close", style: .cancel))
        navigator.present(alert, animated: true)
        return false
    }
}

private extension Locator {
    var found: Found {
        let snippet = Snippet(before: text.before ?? "", after: text.after ?? "")
        return Found(
            chapter: title,
            before: snippet.before,
            text: text.highlight ?? "",
            after: snippet.after,
            progress: locations.totalProgression ?? 0,
            spot: self
        )
    }
}

private extension String {
    var withoutFragment: String { String(prefix { $0 != "#" }) }
}

private extension Place {
    var locator: Locator? {
        AnyURL(string: href).map {
            Locator(
                href: $0,
                mediaType: .xhtml,
                locations: .init(progression: progression, totalProgression: totalProgression)
            )
        }
    }
}

private extension Look {
    var preferences: EPUBPreferences {
        EPUBPreferences(
            backgroundColor: Color(hex: String(format: "#%06X", paper.background & 0xFFFFFF)),
            fontFamily: font == .book ? nil : font == .serif ? .serif : .sansSerif,
            fontSize: size,
            lineHeight: lines.height?.doubleValue,
            pageMargins: Double(margins.points) / 24,
            publisherStyles: lines == .book && align == .book,
            textAlign: align == .book ? nil : align == .left ? .start : .justify,
            textColor: Color(hex: String(format: "#%06X", paper.ink & 0xFFFFFF)),
            theme: paper == .dark ? .dark : paper == .sepia ? .sepia : .light
        )
    }
}

private extension ReadiumShared.Link {
    func flattened(level: Int32) -> [(link: ReadiumShared.Link, level: Int32)] {
        [(self, level)] + children.flatMap { $0.flattened(level: level + 1) }
    }
}
