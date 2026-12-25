import XCTest

final class ReaderTests: XCTestCase {
    private let app = XCUIApplication()

    func testReadiumTurnsPages() {
        read(with: "Readium")
    }

    func testRustTurnsPages() {
        read(with: "Rust")
    }

    private func read(with engine: String) {
        continueAfterFailure = false
        app.launch()
        let book = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Alice")).firstMatch
        XCTAssertTrue(book.waitForExistence(timeout: 30))
        shot("\(engine)-1-shelf")
        book.tap()
        choose(engine)
        if engine == "Readium" {
            XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 30))
        } else {
            XCTAssertFalse(app.webViews.firstMatch.exists)
        }
        showControls()
        shot("\(engine)-2-controls")
        app.buttons["Look"].tap()
        XCTAssertTrue(app.buttons["Sepia"].waitForExistence(timeout: 10))
        app.buttons["Sepia"].tap()
        shot("\(engine)-3-look")
        closeLook()
        app.buttons["Test page turns"].tap()
        Thread.sleep(forTimeInterval: 90)
        let report = app.alerts.firstMatch
        XCTAssertTrue(report.waitForExistence(timeout: 300))
        shot("\(engine)-4-report")
        let text = report.staticTexts.allElementsBoundByIndex.map(\.label).joined(separator: "\n")
        print(engine, text)
        XCTAssertTrue(text.contains("Pages turned: 20"), text)
        report.buttons["Close"].tap()
        app.buttons["Contents"].tap()
        let chapter = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "CHAPTER II.")).firstMatch
        XCTAssertTrue(chapter.waitForExistence(timeout: 10))
        chapter.tap()
        XCTAssertTrue(chapter.waitForNonExistence(timeout: 10))
        let heading = NSPredicate(format: "label CONTAINS %@", "Pool of Tears")
        _ = app.staticTexts.matching(heading).firstMatch.waitForExistence(timeout: 60)
        shot("\(engine)-5-chapter")
        showControls()
        let moved = expectation(for: NSPredicate(format: "value != %@", "0%"), evaluatedWith: app.progressIndicators.firstMatch)
        wait(for: [moved], timeout: 60)
        app.buttons["Back to books"].tap()
        XCTAssertTrue(book.waitForExistence(timeout: 10))
        shot("\(engine)-6-progress")
    }

    private func choose(_ engine: String) {
        showControls()
        app.buttons["Look"].tap()
        let option = app.buttons[engine]
        XCTAssertTrue(option.waitForExistence(timeout: 10))
        if option.isSelected {
            closeLook()
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
        } else {
            option.tap()
        }
        XCTAssertTrue(app.buttons["Contents"].waitForNonExistence(timeout: 30))
    }

    private func closeLook() {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2)).tap()
        XCTAssertTrue(app.buttons["Sepia"].waitForNonExistence(timeout: 10))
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
