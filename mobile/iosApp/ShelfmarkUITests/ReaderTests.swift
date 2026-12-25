import XCTest

final class ReaderTests: XCTestCase {
    private static let server = "http://localhost:8765"
    private let app = XCUIApplication()

    func testABookIsFoundDownloadedAndReadWithoutAConnection() {
        continueAfterFailure = false
        server("online")
        app.launch()
        signIn()
        let book = button("Alice's Adventures")
        XCTAssertTrue(book.waitForExistence(timeout: 30))
        shot("1-library")
        let search = app.searchFields.firstMatch
        search.tap()
        search.typeText("zund")
        XCTAssertTrue(book.waitForNonExistence(timeout: 10))
        XCTAssertTrue(button("Émile").waitForExistence(timeout: 10))
        shot("1-search")
        search.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 4))
        XCTAssertTrue(book.waitForExistence(timeout: 10))
        book.tap()
        let about = NSPredicate(format: "label BEGINSWITH %@", "Alice follows")
        XCTAssertTrue(app.descendants(matching: .any).matching(about).firstMatch.waitForExistence(timeout: 10))
        shot("1-book")
        app.buttons["Read"].tap()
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
        XCTAssertTrue(button("Read on").waitForExistence(timeout: 10))
        shot("6-progress")

        server("offline")
        app.terminate()
        app.launch()
        let notice = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "No connection")).firstMatch
        XCTAssertTrue(notice.waitForExistence(timeout: 60))
        shot("7-offline")
        book.tap()
        XCTAssertTrue(button("Read on").waitForExistence(timeout: 10))
        button("Read on").tap()
        XCTAssertTrue(app.webViews.firstMatch.waitForExistence(timeout: 30))
        server("online")
    }

    private func signIn() {
        let address = app.textFields["Server address"]
        XCTAssertTrue(address.waitForExistence(timeout: 30))
        address.tap()
        address.typeText(Self.server + "\n")
        app.textFields["Name"].tap()
        app.textFields["Name"].typeText("admin\n")
        app.secureTextFields["Password"].tap()
        app.secureTextFields["Password"].typeText("correct horse")
        shot("0-sign-in")
        app.typeText("\n")
        for owner in [app, XCUIApplication(bundleIdentifier: "com.apple.springboard")] {
            let later = owner.buttons["Not Now"]
            if later.waitForExistence(timeout: 5) { later.tap() }
        }
    }

    private func button(_ text: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    private func server(_ state: String) {
        let answered = expectation(description: state)
        URLSession.shared.dataTask(with: URL(string: "\(Self.server)/\(state)")!) { _, response, _ in
            if (response as? HTTPURLResponse)?.statusCode == 204 { answered.fulfill() }
        }.resume()
        wait(for: [answered], timeout: 30)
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
