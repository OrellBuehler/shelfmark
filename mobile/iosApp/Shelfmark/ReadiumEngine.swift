import Combine
import ReadiumNavigator
import ReadiumShared
import Shared
import UIKit

private let edge = 0.3

@MainActor
final class ReadiumEngine: NSObject, ObservableObject, @preconcurrency ReaderEngine {
    @Published private(set) var place: Place?
    @Published private(set) var chapters: [Chapter] = []
    let navigator: EPUBNavigatorViewController
    var onMiddleTap: () -> Void = {}
    private let publication: Publication
    private var links: [ReadiumShared.Link] = []
    private var slide: Bool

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
        let options = NavigatorGoOptions(animated: slide)
        Task {
            if forward {
                await navigator.goForward(options: options)
            } else {
                await navigator.goBackward(options: options)
            }
        }
    }

    func goTo(place: Place) {
        guard let locator = place.locator else { return }
        Task { await navigator.go(to: locator) }
    }

    func goTo(chapter: Chapter) {
        guard let index = chapters.firstIndex(of: chapter) else { return }
        Task { await navigator.go(to: links[index]) }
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
