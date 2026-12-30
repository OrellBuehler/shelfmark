import XCTest

final class WidgetsTests: PhoneTests {
    private let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")

    func testWidgetsShowTheBookAndLeadBackToIt() {
        openLibrary()
        openBook()
        for _ in 0 ..< 3 {
            app.swipeLeft()
            Thread.sleep(forTimeInterval: 6)
        }
        XCUIDevice.shared.press(.home)
        add("Current book", wide: true)
        add("Reading today", wide: false)
        let book = onHome("Alice's Adventures")
        XCTAssertTrue(book.waitForExistence(timeout: 30))
        shot("widgets")

        app.terminate()
        book.tap()
        XCTAssertTrue(app.wait(for: .runningForeground, timeout: 30))
        closeGuide()
        showControls()
        shot("widgets-book")
        app.buttons["Back to books"].tap()
        XCUIDevice.shared.press(.home)
        onHome("days in a row").tap()
        XCTAssertTrue(app.buttons["Edit goals"].waitForExistence(timeout: 30))
        shot("widgets-insights")
    }

    private func onHome(_ text: String) -> XCUIElement {
        springboard.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    private func add(_ name: String, wide: Bool) {
        springboard.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.7)).press(forDuration: 3)
        tap(springboard.buttons["Edit"])
        tap(springboard.buttons["Add Widget"])
        tap(springboard.searchFields.firstMatch)
        springboard.typeText("Shelfmark")
        tap(springboard.collectionViews.cells.matching(NSPredicate(format: "label CONTAINS 'Shelfmark'")).firstMatch)
        shot("widgets-gallery")
        for _ in 0 ..< 4 {
            if springboard.staticTexts[name].isHittable { break }
            springboard.swipeLeft()
        }
        if wide { springboard.swipeLeft() }
        shot("widgets-gallery-\(name)")
        tap(springboard.buttons.matching(NSPredicate(format: "label CONTAINS 'Add Widget'")).firstMatch)
        tap(springboard.buttons["Done"])
    }

    private func tap(_ element: XCUIElement) {
        if !element.waitForExistence(timeout: 15) {
            shot("widgets-missing")
            let tree = XCTAttachment(string: springboard.debugDescription)
            tree.name = "springboard"
            tree.lifetime = .keepAlways
            add(tree)
        }
        element.tap()
    }
}
