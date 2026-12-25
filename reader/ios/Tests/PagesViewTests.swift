@testable import ShelfmarkReader
import XCTest

let paper = Style(
    fontSize: 18,
    marginTop: 60,
    marginRight: 24,
    marginBottom: 40,
    marginLeft: 24,
    background: 0xFCFEFD,
    ink: 0x111E18,
    link: 0x1F5FBF
)

@MainActor
final class PagesViewTests: XCTestCase {
    private let size = CGSize(width: 402, height: 874)
    private let heading: UInt32 = 2

    private func book(_ size: CGSize, name: String = "sample") throws -> EpubReader {
        let file = try XCTUnwrap(Bundle.module.url(forResource: name, withExtension: "epub"))
        let screen = Screen(width: UInt32(size.width * 3), height: UInt32(size.height * 3), density: 3)
        return try EpubReader.open(path: file.path, screen: screen, style: paper)
    }

    private func wait(_ what: String, until done: @escaping () -> Bool) {
        let expectation = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in done() }, object: nil)
        expectation.expectationDescription = what
        wait(for: [expectation], timeout: 90)
    }

    private func shot(_ view: UIView, _ name: String) {
        let image = UIGraphicsImageRenderer(bounds: view.bounds).image { view.layer.render(in: $0.cgContext) }
        let attachment = XCTAttachment(image: image)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }

    func testTurnsPagesWithoutLosingTaps() throws {
        let reader = try book(size)
        XCTAssertEqual(reader.info().title, "The Light Behind the Breakwater")
        XCTAssertEqual(reader.contents().map(\.title), ["The Light", "Later that day", "The Notebook"])

        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        var shown: Page?
        var place: Locator?
        view.onPage = { shown = $0; place = $1 }
        view.onError = { XCTFail("\($0)") }
        view.open(reader, style: paper)
        view.layoutIfNeeded()
        wait("the first page") { shown != nil }
        shot(view, "1-first")

        var expected = try reader.firstPage()
        for _ in 0 ..< 10 {
            view.tap(at: CGPoint(x: 390, y: 400))
            expected = try XCTUnwrap(reader.nextPage(page: expected))
        }
        wait("ten pages later") { shown == expected }
        shot(view, "2-later")

        let kept = try XCTUnwrap(place)
        var dark = paper
        dark.background = 0x111916
        dark.ink = 0xEBF2EF
        dark.bookColors = false
        dark.fontSize = 24
        shown = nil
        view.restyle(dark)
        wait("the new look") { shown != nil }
        let page = try XCTUnwrap(shown)
        let start = try XCTUnwrap(reader.findLocator(locator: kept)).start
        XCTAssertTrue(page.start <= start && start < page.end)
        shot(view, "3-dark")

        shown = nil
        view.go(to: "OPS/two.xhtml")
        wait("the second chapter") { shown?.section == 1 }
        shot(view, "4-chapter")
        XCTAssertFalse(view.accessibilityElements?.isEmpty ?? true)
    }

    func testShowsTwoPagesOnWideScreens() throws {
        let size = CGSize(width: 1180, height: 820)
        let reader = try book(size)
        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        var shown: Page?
        view.onPage = { page, _ in shown = page }
        view.onError = { XCTFail("\($0)") }
        view.open(reader, style: paper)
        view.layoutIfNeeded()
        let first = try reader.firstPage()
        wait("the first two pages") { shown == first }
        XCTAssertEqual(try reader.spread(page: first).count, 2)
        shot(view, "5-wide")

        view.tap(at: CGPoint(x: 1170, y: 400))
        let next = try reader.nextPage(page: first)
        XCTAssertNotEqual(next?.index, 1)
        wait("the next two pages") { shown == next }
    }

    func testScrollsThroughTheBook() throws {
        let reader = try book(size)
        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        view.slides = false
        var shown: Page?
        var start: UInt32 = 0
        view.onPage = { page, place in
            shown = page
            start = (try? reader.findLocator(locator: place))?.start ?? 0
        }
        view.onError = { XCTFail("\($0)") }
        var style = paper
        style.scroll = true
        view.open(reader, style: style)
        view.layoutIfNeeded()
        wait("the first page") { shown != nil }
        XCTAssertEqual(view.scrolling, .book)
        XCTAssertEqual(start, heading)
        shot(view, "6-scroll")

        for _ in 0 ..< 4 {
            let before = start
            view.tap(at: CGPoint(x: 390, y: 400))
            wait("a place further down") { start > before + 200 }
        }
        var before = start
        view.tap(at: CGPoint(x: 10, y: 400))
        wait("a place further up") { start + 200 < before }
        shot(view, "7-scrolled")

        before = start
        shown = nil
        style.fontSize = 24
        view.restyle(style)
        wait("larger text") { shown != nil }
        XCTAssertLessThan(abs(Int(start) - Int(before)), 200)

        view.go(to: "OPS/two.xhtml")
        wait("the second chapter") { shown?.section == 1 }
        XCTAssertEqual(start, heading)
        shot(view, "8-chapter")
        view.turn(forward: false)
        wait("the end of the first chapter") { shown?.section == 0 }
        shot(view, "9-between-chapters")

        style.scroll = false
        shown = nil
        view.restyle(style)
        wait("pages again") { shown != nil }
        XCTAssertEqual(view.scrolling, .no)
    }

    func testScrollsVerticalTextSideways() throws {
        let reader = try book(size, name: "lighthouse")
        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        view.slides = false
        var shown: Page?
        var start: UInt32 = 0
        view.onPage = { page, place in
            shown = page
            start = (try? reader.findLocator(locator: place))?.start ?? 0
        }
        view.onError = { XCTFail("\($0)") }
        view.open(reader, style: paper)
        view.layoutIfNeeded()
        wait("the first page") { shown != nil }
        XCTAssertEqual(view.scrolling, .chapter)
        XCTAssertEqual(view.axis, .left)
        XCTAssertEqual(start, 0)
        shot(view, "10-sideways")

        for _ in 0 ..< 2 {
            let before = start
            view.tap(at: CGPoint(x: 10, y: 400))
            wait("a place further left") { start > before + 200 }
        }
        shot(view, "11-further")
        let before = start
        view.tap(at: CGPoint(x: 390, y: 400))
        wait("a place further right") { start + 200 < before }
        while shown?.section == 0 {
            let before = (shown, start)
            view.turn(forward: true)
            wait("a place after \(before)") { shown != before.0 || start != before.1 }
        }
        XCTAssertEqual(start, 0)
        view.turn(forward: false)
        wait("the end of the first chapter") { shown?.section == 0 }
        shot(view, "12-chapter")
    }

    func testDrawsAPageQuickly() throws {
        let reader = try book(size)
        let page = try reader.firstPage()
        measure {
            _ = try? reader.render(page: page, marks: [])
        }
    }
}
