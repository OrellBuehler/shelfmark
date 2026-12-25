import XCTest

final class ScreensTests: PhoneTests {
    func testABookIsContinuedAndReadAloud() {
        openLibrary()
        server("read")
        app.terminate()
        app.launch()
        let book = app.buttons["Continue Alice's Adventures in Wonderland, 40%"]
        XCTAssertTrue(book.waitForExistence(timeout: 60))
        shot("continue-1")
        book.tap()
        waitUntilGone(book)
        choose("Rust")
        showControls()
        app.buttons["Read aloud"].tap()
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 30))
        Thread.sleep(forTimeInterval: 5)
        shot("aloud-1")
        app.buttons["Next sentence"].tap()
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 10))
        app.buttons["Pause"].tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 10))
        app.buttons["Stop reading aloud"].tap()
        XCTAssertTrue(app.buttons["Read aloud"].waitForExistence(timeout: 10))
        app.buttons["Back to books"].tap()

        XCTAssertTrue(app.buttons["Settings"].waitForExistence(timeout: 30))
        app.buttons["Settings"].tap()
        XCTAssertTrue(button("Appearance").waitForExistence(timeout: 10))
        button("Appearance").tap()
        XCTAssertTrue(button("Mulberry").waitForExistence(timeout: 10))
        button("Mulberry").tap()
        shot("theme-1")
        button("Spruce").tap()
        app.navigationBars["Appearance"].buttons.firstMatch.tap()
        XCTAssertTrue(button("Downloads").waitForExistence(timeout: 10))
        button("Downloads").tap()
        XCTAssertTrue(text("Alice's Adventures").waitForExistence(timeout: 30))
        shot("downloads-1")
    }
}
