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

    private func area(_ text: String, on page: Page, of reader: EpubReader) throws -> CGRect {
        let range = try XCTUnwrap(reader.search(section: page.section, query: text).first).range
        let area = try XCTUnwrap(reader.areas(page: page, range: range).first)
        return CGRect(x: Double(area.x) / 3, y: Double(area.y) / 3, width: Double(area.width) / 3, height: Double(area.height) / 3)
    }

    private func pull(_ view: PagesView, from start: CGPoint, to end: CGPoint) {
        XCTAssertTrue(view.selector.canGrab(at: start), "no handle at \(start)")
        view.selector.grab(at: start)
        view.selector.move(to: CGPoint(x: (start.x + end.x) / 2, y: (start.y + end.y) / 2))
        view.selector.move(to: end)
        view.selector.letGo()
    }

    func testSelectsText() throws {
        let reader = try book(size)
        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        var shown: Page?
        var selection: Selection?
        var taps = 0
        view.onPage = { page, _ in shown = page }
        view.onError = { XCTFail("\($0)") }
        view.onSelect = { selection = $0 }
        view.onTap = { taps += 1 }
        view.open(reader, style: paper)
        view.layoutIfNeeded()
        wait("the first page") { shown != nil }
        let first = try XCTUnwrap(shown)

        let word = try area("bells", on: first, of: reader)
        view.selector.press(at: CGPoint(x: word.midX, y: word.midY))
        view.selector.letGo()
        wait("the word") { selection != nil }
        XCTAssertEqual(selection?.text, "bells")
        XCTAssertEqual(try XCTUnwrap(selection?.areas.first).minX, word.minX, accuracy: 1)
        XCTAssertEqual(try XCTUnwrap(selection?.areas.first).maxX, word.maxX, accuracy: 1)

        let end = try area("hour", on: first, of: reader)
        pull(view, from: CGPoint(x: word.maxX, y: word.maxY + 6), to: CGPoint(x: end.maxX, y: end.maxY + 6))
        wait("a later end") { selection?.text.hasSuffix(" hour") == true }
        let start = try area("Some", on: first, of: reader)
        pull(view, from: CGPoint(x: word.minX, y: word.minY - 6), to: CGPoint(x: start.minX, y: start.minY - 6))
        wait("an earlier start") { selection?.text.hasPrefix("Some readers ") == true }
        XCTAssertEqual(selection?.text.hasSuffix(" hour"), true)
        shot(view, "13-selection")

        view.tap(at: CGPoint(x: 390, y: 800))
        XCTAssertNil(selection)
        XCTAssertEqual(view.target, 0)
        XCTAssertEqual(taps, 0)

        view.selector.press(at: CGPoint(x: word.midX, y: word.midY))
        view.selector.move(to: CGPoint(x: 200, y: 700))
        view.selector.move(to: CGPoint(x: 390, y: 860))
        wait("the next page") { shown != first }
        view.selector.move(to: CGPoint(x: 200, y: 300))
        view.selector.letGo()
        wait("a selection over two pages") { selection != nil }
        let range = try XCTUnwrap(selection?.range)
        let page = try XCTUnwrap(shown)
        XCTAssertEqual(selection?.text.hasPrefix("bells "), true)
        XCTAssertTrue(range.end > page.start && range.end < page.end, "\(range) on \(page)")
        shot(view, "14-over-two-pages")
        view.turn(forward: false)
        XCTAssertNil(selection)
    }

    func testTellsTapsOnMarks() throws {
        let reader = try book(size)
        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        var shown: Page?
        var marked: (index: Int, areas: [CGRect])?
        view.onPage = { page, _ in shown = page }
        view.onError = { XCTFail("\($0)") }
        view.onMark = { marked = ($0, $1) }
        view.open(reader, style: paper)
        view.layoutIfNeeded()
        wait("the first page") { shown != nil }
        let page = try XCTUnwrap(shown)

        let ranges = try ["Marta", "bells", "hour"].map { try XCTUnwrap(reader.search(section: 0, query: $0).first).range }
        let long = TextRange(section: 0, start: ranges[0].start, end: ranges[2].end)
        shown = nil
        view.marks = [Mark(range: long, color: 0xFFE066), Mark(range: ranges[1], color: 0x9AD0FF)]
        wait("the marks") { shown != nil }
        let inner = try area("bells", on: page, of: reader)
        view.tap(at: CGPoint(x: inner.midX, y: inner.midY))
        XCTAssertEqual(marked?.index, 1)
        XCTAssertEqual(try XCTUnwrap(marked?.areas.first).midX, inner.midX, accuracy: 1)
        let outer = try area("Marta", on: page, of: reader)
        view.tap(at: CGPoint(x: outer.midX, y: outer.midY))
        XCTAssertEqual(marked?.index, 0)
        XCTAssertEqual(marked?.areas.count, try reader.areas(page: page, range: long).count)
        marked = nil
        view.tap(at: CGPoint(x: outer.minX - 5, y: outer.midY))
        XCTAssertEqual(marked?.index, 0)
        XCTAssertEqual(view.target, 0)
        shot(view, "15-marks")
    }

    func testSelectsWhileScrolling() throws {
        let reader = try book(size)
        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        view.slides = false
        var shown: Page?
        var start: UInt32 = 0
        var selection: Selection?
        view.onPage = { page, place in
            shown = page
            start = (try? reader.findLocator(locator: place))?.start ?? 0
        }
        view.onError = { XCTFail("\($0)") }
        view.onSelect = { selection = $0 }
        var style = paper
        style.scroll = true
        view.open(reader, style: style)
        view.layoutIfNeeded()
        wait("the first page") { shown != nil }

        let word = try area("bells", on: XCTUnwrap(shown), of: reader)
        view.selector.press(at: CGPoint(x: word.midX, y: word.midY))
        view.selector.move(to: CGPoint(x: 200, y: 400))
        view.selector.move(to: CGPoint(x: 200, y: 860))
        wait("a place further down") { start > 1000 }
        XCTAssertNil(selection)
        view.selector.letGo()
        wait("a long selection") { selection != nil }
        let long = try XCTUnwrap(selection)
        XCTAssertTrue(long.text.hasPrefix("bells "))
        XCTAssertGreaterThan(long.range.end, start + 300)
        shot(view, "16-selected-while-scrolling")

        view.turn(forward: false)
        wait("new areas") { selection.map { $0.areas != long.areas } == true }
        XCTAssertEqual(selection?.range, long.range)
        view.clearSelection()
        XCTAssertNil(selection)
    }

    func testDrawsAPageQuickly() throws {
        let reader = try book(size)
        let page = try reader.firstPage()
        measure {
            _ = try? reader.render(page: page, marks: [])
        }
    }
}
