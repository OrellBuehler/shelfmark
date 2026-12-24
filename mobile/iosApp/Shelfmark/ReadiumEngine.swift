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
        x: Math.min(Math.abs(window.scrollX), document.scrollingElement.scrollWidth - window.innerWidth),
        raw: window.scrollX,
        width: document.scrollingElement.scrollWidth
    }
    : null
"""

private struct Spot {
    let href: String
    let x: Double
}

private func trace(_ text: String) {
    NSLog("%@", "TURNS " + text)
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
            links = entries.map(\.link)
            chapters = entries.map { Chapter(title: $0.link.title ?? "", href: $0.link.href, level: $0.level) }
        }
    }

    func turn(forward: Bool) {
        turns += forward ? 1 : -1
        trace("tap, turns \(turns), moving \(moving)")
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
            trace("rest, turns \(turns), misses \(misses)")
            target = nil
            turns = 0
            moving = false
            for wait in [300, 700, 2000] where !moving {
                try? await Task.sleep(for: .milliseconds(wait))
                let result = await navigator.evaluateJavaScript(spotScript)
                trace("later \(moving) \(result)")
            }
        }
    }

    private func step() async -> Bool {
        if let target {
            turns = 0
            guard await navigator.go(to: target) else { return false }
            spot = await currentSpot()
            trace("jumped to \(spot?.href ?? "nil")")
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
        trace("turn, turns \(turns), animated \(options.animated)")
        guard await (turn > 0 ? navigator.goForward(options: options) : navigator.goBackward(options: options)) else {
            trace("refused")
            return false
        }
        let before = spot
        trace("turned")
        for _ in 0 ..< 6 {
            spot = await currentSpot()
            trace("from \(before?.href ?? "nil") \(before?.x ?? -1) to \(spot?.href ?? "nil") \(spot?.x ?? -1)")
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
                    if let raw = found["raw"] as? Double, abs(raw) != x { trace("beyond the end \(found)") }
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
        trace("at \(locator.href.string) \(locator.locations.progression ?? -1)")
        place = Place(
            href: locator.href.string,
            progression: locator.locations.progression ?? 0,
            totalProgression: locator.locations.totalProgression ?? 0
        )
    }

    func navigator(_: Navigator, presentError _: NavigatorError) {}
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
            fontFamily: serif ? .serif : .sansSerif,
            fontSize: size,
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
