import XCTest

class PhoneTests: XCTestCase {
    private static let server = "http://localhost:8765"
    let app = XCUIApplication()

    @discardableResult func openLibrary() -> XCUIElement {
        continueAfterFailure = false
        server("online")
        app.launch()
        let book = button("Alice's Adventures")
        let library = app.tabBars.buttons["Library"]
        let address = app.textFields["Server address"]
        for _ in 0 ..< 60 {
            if library.exists || address.exists { break }
            Thread.sleep(forTimeInterval: 1)
        }
        if address.exists {
            signIn(address)
            XCTAssertTrue(book.waitForExistence(timeout: 30))
            app.terminate()
            app.launch()
        }
        XCTAssertTrue(library.waitForExistence(timeout: 60))
        library.tap()
        XCTAssertTrue(book.waitForExistence(timeout: 60))
        return book
    }

    func reveal(_ element: XCUIElement) {
        for _ in 0 ..< 8 where !element.waitForExistence(timeout: 2) || !element.isHittable { app.swipeUp() }
    }

    func waitUntilGone(_ button: XCUIElement) {
        for _ in 0 ..< 30 {
            if !button.isHittable { return }
            Thread.sleep(forTimeInterval: 1)
        }
    }

    func openBook() {
        button("Alice's Adventures").tap()
        let read = button("Read")
        XCTAssertTrue(read.waitForExistence(timeout: 10))
        read.tap()
        waitUntilGone(read)
        closeGuide()
    }

    func closeGuide() {
        let done = app.buttons["Got it"]
        for _ in 0 ..< 5 {
            if done.exists || text("Continued from").exists { break }
            Thread.sleep(forTimeInterval: 1)
        }
        guard done.exists else { return }
        shot("guide")
        done.tap()
        XCTAssertTrue(done.waitForNonExistence(timeout: 10))
    }

    private func signIn(_ address: XCUIElement) {
        fillIn(address, Self.server, password: "correct horse")
        shot("0-sign-in")
        app.typeText("\n")
        let code = app.textFields["Code"]
        XCTAssertTrue(code.waitForExistence(timeout: 30))
        code.tap()
        code.typeText("123456")
        shot("0-sign-in-code")
        app.buttons["Sign in"].tap()
    }

    func fillIn(_ address: XCUIElement, _ server: String, password: String) {
        address.tap()
        address.typeText(server + "\n")
        app.textFields["Name"].tap()
        app.textFields["Name"].typeText("admin\n")
        app.secureTextFields["Password"].tap()
        app.secureTextFields["Password"].typeText(password)
    }

    func text(_ text: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    func button(_ text: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND NOT label BEGINSWITH 'Continue '", text)).firstMatch
    }

    func find(_ text: String) {
        let search = app.searchFields.firstMatch
        for _ in 0 ..< 5 {
            search.tap()
            if app.keyboards.firstMatch.waitForExistence(timeout: 20) { break }
        }
        search.typeText(text)
    }

    func server(_ state: String) {
        let answered = expectation(description: state)
        URLSession.shared.dataTask(with: URL(string: "\(Self.server)/\(state)")!) { _, response, _ in
            if (response as? HTTPURLResponse)?.statusCode == 204 { answered.fulfill() }
        }.resume()
        wait(for: [answered], timeout: 30)
    }

    func openLook() {
        app.buttons["Look"].tap()
        let bar = app.navigationBars["Look"]
        XCTAssertTrue(bar.waitForExistence(timeout: 10))
        let grip = bar.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.5))
        grip.press(forDuration: 0.1, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.3, dy: 0.05)))
        XCTAssertTrue(app.buttons["Sepia"].waitForExistence(timeout: 10))
    }

    func closeLook() {
        app.buttons["Done"].tap()
        XCTAssertTrue(app.buttons["Done"].waitForNonExistence(timeout: 10))
    }

    func reach(_ row: XCUIElement) {
        for _ in 0 ..< 8 {
            if row.exists, row.isHittable { return }
            app.swipeUp(velocity: .slow)
        }
        XCTAssertTrue(row.isHittable)
    }

    func showControls() {
        for _ in 0 ..< 10 {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
            if app.buttons["Contents"].waitForExistence(timeout: 3) { return }
        }
        shot("no-controls")
        XCTFail("The reader never showed its controls")
    }

    func shot(_ name: String) {
        Thread.sleep(forTimeInterval: 1)
        keep(XCUIScreen.main.screenshot(), name)
    }

    func keep(_ picture: XCUIScreenshot, _ name: String) {
        let attachment = XCTAttachment(screenshot: picture)
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
