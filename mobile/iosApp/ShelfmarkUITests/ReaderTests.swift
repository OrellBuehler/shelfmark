import XCTest

final class ReaderTests: XCTestCase {
    private let app = XCUIApplication()

    func testABookOpensAndTurnsItsPages() {
        continueAfterFailure = false
        app.launch()
        let book = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Alice")).firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 30))
        shot("1-shelf")
        book.tap()
        XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 30))
        showControls()
        shot("2-controls")
        app.buttons["Look"].tap()
        XCTAssertTrue(app.buttons["Sepia"].waitForExistence(timeout: 10))
        app.buttons["Sepia"].tap()
        shot("3-look")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2)).tap()
        XCTAssertTrue(app.buttons["Sepia"].waitForNonExistence(timeout: 10))
        app.buttons["Test page turns"].tap()
        Thread.sleep(forTimeInterval: 90)
        let report = app.alerts.firstMatch
        XCTAssertTrue(report.waitForExistence(timeout: 300))
        shot("4-report")
        let text = report.staticTexts.allElementsBoundByIndex.map(\.label).joined(separator: "\n")
        print(text)
        XCTAssertTrue(text.contains("Pages turned: 20"), text)
        for round in 2 ... 4 {
            report.buttons["Close"].tap()
            if !app.buttons["Test page turns"].waitForExistence(timeout: 5) { showControls() }
            XCTAssertTrue(app.staticTexts["0%"].waitForExistence(timeout: 120))
            Thread.sleep(forTimeInterval: 3)
            app.buttons["Test page turns"].tap()
            Thread.sleep(forTimeInterval: 60)
            XCTAssertTrue(report.waitForExistence(timeout: 300))
            shot("4-report-\(round)")
        }
        report.buttons["Close"].tap()
        app.buttons["Contents"].tap()
        let chapter = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "CHAPTER II.")).firstMatch
        XCTAssertTrue(chapter.waitForExistence(timeout: 10))
        chapter.tap()
        XCTAssertTrue(chapter.waitForNonExistence(timeout: 10))
        let heading = NSPredicate(format: "label CONTAINS %@", "Pool of Tears")
        _ = app.webViews.staticTexts.matching(heading).firstMatch.waitForExistence(timeout: 60)
        shot("5-chapter")
        showControls()
        XCTAssertTrue(app.staticTexts["0%"].waitForNonExistence(timeout: 60))
        app.buttons["Back to books"].tap()
        XCTAssertTrue(book.waitForExistence(timeout: 10))
        shot("6-progress")
    }

    private func showControls() {
        for _ in 0 ..< 10 {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
            if app.buttons["Contents"].waitForExistence(timeout: 3) { return }
        }
        shot("no-controls")
        XCTFail("The reader never showed its controls")
    }

    private func shot(_ name: String) {
        Thread.sleep(forTimeInterval: 1)
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
