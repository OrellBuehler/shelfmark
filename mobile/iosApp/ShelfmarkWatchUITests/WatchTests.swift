import XCTest

final class WatchTests: XCTestCase {
    private static let server = "http://localhost:8765"
    private let app = XCUIApplication()

    override func setUp() {
        continueAfterFailure = false
        server("online")
    }

    func testAnAudiobookPlaysWithoutAConnection() {
        open(account: "")
        XCTAssertTrue(text("Open Shelfmark on your iPhone").waitForExistence(timeout: 60))
        shot("welcome")

        signIn()
        let songs = button("Songs of the Estuary")
        XCTAssertTrue(songs.waitForExistence(timeout: 60))
        shot("books")
        songs.tap()
        XCTAssertTrue(button("Download").waitForExistence(timeout: 20))
        shot("book")
        reach(button("Download"))
        button("Download").tap()
        XCTAssertTrue(button("Remove from watch").waitForExistence(timeout: 90))
        shot("downloaded")

        server("offline")
        app.terminate()
        signIn()
        XCTAssertTrue(text("On this watch").waitForExistence(timeout: 60))
        shot("books-downloaded")
        songs.tap()
        let listen = button("Listen")
        XCTAssertTrue(listen.waitForExistence(timeout: 20))
        listen.tap()
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 60))
        shot("player")
        app.buttons["Forward 30 seconds"].tap()
        app.buttons["Pause"].tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 20))
        app.buttons["Chapters and speed"].tap()
        XCTAssertTrue(text("Sleep timer").waitForExistence(timeout: 20))
        shot("choices")
        let second = button("Songs of the Estuary 2")
        reach(second)
        shot("chapters")
        second.tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 20))
        shot("second-chapter")
        app.navigationBars.buttons.firstMatch.tap()
        reach(button("Remove from watch"))
        button("Remove from watch").tap()
        XCTAssertTrue(button("Download").waitForExistence(timeout: 20))
        server("online")
    }

    private func signIn() {
        let token = String(repeating: "a", count: 64)
        open(account: #"{"address":"\#(Self.server)","user":1,"name":"admin","token":"\#(token)","isAdmin":true}"#)
    }

    private func open(account: String) {
        app.launchEnvironment["ACCOUNT"] = account
        app.launch()
    }

    private func text(_ text: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    private func button(_ text: String) -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label CONTAINS %@", text)).firstMatch
    }

    private func reach(_ element: XCUIElement) {
        for _ in 0 ..< 8 where !element.exists || !element.isHittable { app.swipeUp(velocity: .slow) }
        XCTAssertTrue(element.isHittable)
    }

    private func server(_ state: String) {
        let answered = expectation(description: state)
        URLSession.shared.dataTask(with: URL(string: "\(Self.server)/\(state)")!) { _, response, _ in
            if (response as? HTTPURLResponse)?.statusCode == 204 { answered.fulfill() }
        }.resume()
        wait(for: [answered], timeout: 30)
    }

    private func shot(_ name: String) {
        Thread.sleep(forTimeInterval: 1)
        let attachment = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        attachment.name = name
        attachment.lifetime = .keepAlways
        add(attachment)
    }
}
