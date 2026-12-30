import XCTest

final class StoreTests: PhoneTests {
    func testThePicturesForTheAppStoreAreTaken() throws {
        guard let password = ProcessInfo.processInfo.environment["STORE_PASSWORD"] else {
            throw XCTSkip("The app-store workflow runs this with the demo library")
        }
        continueAfterFailure = false
        app.launch()
        let library = app.tabBars.buttons["Library"]
        let address = app.textFields["Server address"]
        for _ in 0 ..< 60 {
            if library.exists || address.exists { break }
            Thread.sleep(forTimeInterval: 1)
        }
        if address.exists {
            fillIn(address, "http://localhost:8080", password: password)
            app.typeText("\n")
            XCTAssertTrue(library.waitForExistence(timeout: 60))
            Thread.sleep(forTimeInterval: 10)
            app.terminate()
            app.launch()
        }
        XCTAssertTrue(library.waitForExistence(timeout: 60))
        for _ in 0 ..< 5 where !button("Authors").exists {
            library.tap()
            _ = button("Authors").waitForExistence(timeout: 5)
        }
        XCTAssertTrue(button("Authors").exists)
        let book = button("Pride and Prejudice")
        XCTAssertTrue(book.waitForExistence(timeout: 60))
        picture("library")

        app.tabBars.buttons["Home"].tap()
        XCTAssertTrue(app.staticTexts["Recently added"].waitForExistence(timeout: 30))
        picture("home")

        app.tabBars.buttons["Insights"].tap()
        XCTAssertTrue(app.segmentedControls.buttons["Month"].waitForExistence(timeout: 30))
        app.segmentedControls.buttons["Month"].tap()
        if Calendar.current.component(.day, from: .now) < 15 { app.buttons["Earlier"].tap() }
        picture("insights")

        library.tap()
        book.tap()
        let read = button("Read on")
        XCTAssertTrue(read.waitForExistence(timeout: 30))
        picture("book")
        read.tap()
        waitUntilGone(read)
        closeGuide()
        XCTAssertTrue(text("Continued from").waitForNonExistence(timeout: 60))
        picture("page")
        showControls()
        picture("page-controls")
        openLook()
        app.buttons["Dark"].tap()
        picture("look")
        closeLook()
        hideControls()
        picture("page-dark")
        showControls()
        openLook()
        app.buttons["Light"].tap()
        closeLook()
        app.buttons["Contents"].tap()
        XCTAssertTrue(app.buttons["Highlights"].waitForExistence(timeout: 10))
        app.buttons["Highlights"].tap()
        XCTAssertTrue(button("ardently I admire").waitForExistence(timeout: 10))
        picture("highlights")
        app.terminate()

        app.launch()
        XCTAssertTrue(library.waitForExistence(timeout: 60))
        library.tap()
        let heard = button("Alice's Adventures")
        XCTAssertTrue(heard.waitForExistence(timeout: 60))
        heard.tap()
        let listen = button("Listen on")
        XCTAssertTrue(listen.waitForExistence(timeout: 30))
        listen.tap()
        openPlayer()
        picture("player")
    }

    private func openPlayer() {
        let small = app.buttons.matching(NSPredicate(format: "label CONTAINS %@ AND NOT label CONTAINS 'Listen'", "Alice's Adventures")).firstMatch
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 60))
        small.tap()
        XCTAssertTrue(app.buttons["Bookmarks"].waitForExistence(timeout: 10))
    }

    private func hideControls() {
        for _ in 0 ..< 5 {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
            if app.buttons["Contents"].waitForNonExistence(timeout: 3) { return }
        }
    }

    private func picture(_ name: String) {
        Thread.sleep(forTimeInterval: 4)
        shot("store-\(name)")
    }
}
