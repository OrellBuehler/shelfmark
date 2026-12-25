@testable import ShelfmarkReader
import XCTest

final class StripTests: XCTestCase {
    private let heights = [-1: 900, 0: 1000, 1: 400, 2: 1000, 3: 700]

    private func strip(_ indices: ClosedRange<Int>) -> Strip {
        var strip = Strip(height: 1000)
        strip.place(heights.filter { indices.contains($0.key) }.mapValues { height in
            Page(section: 0, index: 0, count: 1, start: 0, end: 0, height: UInt32(height), at: 0)
        })
        return strip
    }

    func testPlacesPagesBelowEachOther() {
        let strip = strip(-1 ... 2)
        XCTAssertEqual((-1 ... 2).map { strip.tops[$0] }, [-900, 0, 1000, 1400])
        XCTAssertEqual(strip.bottoms[2], 2400)
        XCTAssertEqual([-2000, -1, 0, 1399, 1400, 9000].map { strip.index(at: $0) }, [-1, -1, 0, 1, 2, 2])
    }

    func testLoadsWhatIsNearTheScreen() {
        let one = strip(0 ... 0)
        XCTAssertEqual(one.missing(from: 0, offset: 0, first: -9, last: 9) { _ in false }, 0)
        XCTAssertEqual(one.missing(from: 0, offset: 0, first: -9, last: 9) { $0 == 0 }, 1)
        XCTAssertEqual(one.missing(from: 0, offset: 0, first: -9, last: 0) { $0 == 0 }, -1)
        XCTAssertNil(one.missing(from: 0, offset: 0, first: 0, last: 0) { $0 == 0 })
        let more = strip(-1 ... 3)
        XCTAssertNil(more.missing(from: 0, offset: 0, first: -1, last: 9) { $0 < 3 })
        XCTAssertEqual(more.missing(from: 2, offset: 2100, first: -9, last: 9) { $0 < 3 }, 3)
        XCTAssertFalse(more.isNear(-1, offset: 2100))
        XCTAssertTrue(more.isNear(0, offset: 2100))
    }

    func testEndsWhereTheBookEnds() {
        let strip = strip(0 ... 3)
        XCTAssertEqual(strip.limits(first: 0, last: 3).least, 0)
        XCTAssertEqual(strip.limits(first: 0, last: 3).most, 2100)
        XCTAssertEqual(strip.limits(first: .min, last: .max).least, -.infinity)
        XCTAssertEqual(strip.limits(first: .min, last: .max).most, .infinity)
        XCTAssertEqual(strip.turned(from: 100, forward: true), 950)
        XCTAssertEqual(strip.turned(from: 950, forward: false), 100)
    }
}
