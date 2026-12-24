import Combine
import ReadiumNavigator
import ReadiumShared
import Shared
import UIKit

private let edge = 0.3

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
    private var loaded = false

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
        Task {
            var misses = 0
            while target != nil || turns != 0, misses < 120 {
                let started = Date()
                let moved = await step()
                trace("step \(moved) \(Int(Date().timeIntervalSince(started) * 1000)) ms, turns \(turns)")
                if moved {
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
            await load()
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
        trace("turn \(turn)")
        guard await (turn > 0 ? navigator.goForward(options: options) : navigator.goBackward(options: options)) else { return false }
        turns -= turn
        await load()
        return true
    }

    private func load() async {
        loaded = false
        Task {
            for _ in 0 ..< 1000 {
                if case .success = await navigator.evaluateJavaScript("0") { break }
                try? await Task.sleep(for: .milliseconds(10))
            }
            loaded = true
        }
        for _ in 0 ..< 3000 where !loaded {
            try? await Task.sleep(for: .milliseconds(10))
        }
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
