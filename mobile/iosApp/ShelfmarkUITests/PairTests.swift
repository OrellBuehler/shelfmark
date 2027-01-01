import XCTest

final class PairTests: PhoneTests {
    func testTheWatchDoesWhatTheIPhoneAsks() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["PAIRED"] != nil)
        openLibrary()
        continueAfterFailure = true
        app.segmentedControls.buttons["Audiobooks"].tap()
        let watch = button("Apple Watch")
        XCTAssertTrue(watch.waitForExistence(timeout: 60))
        shot("pair-1-library")
        watch.tap()
        let add = app.buttons["Add The Quiet Orchard to your watch"]
        XCTAssertTrue(add.waitForExistence(timeout: 20))
        add.tap()
        Thread.sleep(forTimeInterval: 1)
        shot("pair-2-asked")
        let there = app.staticTexts.matching(identifier: "On your watch")
        for _ in 0 ..< 60 where there.count < 2 { Thread.sleep(forTimeInterval: 2) }
        XCTAssertEqual(there.count, 2)
        shot("pair-3-there")
        Thread.sleep(forTimeInterval: 15)
        app.buttons["Remove The Quiet Orchard from your watch"].tap()
        shot("pair-4-removing")
        XCTAssertTrue(add.waitForExistence(timeout: 300))
        shot("pair-5-removed")
    }
    func testTheWatchWorksInTheBackground() throws {
        try XCTSkipUnless(ProcessInfo.processInfo.environment["PAIRED"] != nil)
        openLibrary()
        continueAfterFailure = true
        app.segmentedControls.buttons["Audiobooks"].tap()
        let watch = button("Apple Watch")
        XCTAssertTrue(watch.waitForExistence(timeout: 60))
        watch.tap()
        let add = app.buttons["Add Songs of the Estuary to your watch"]
        let remove = app.buttons["Remove Songs of the Estuary from your watch"]
        if add.waitForExistence(timeout: 10) {
            add.tap()
            let there = app.staticTexts.matching(identifier: "On your watch")
            for _ in 0 ..< 75 where there.count < 2 { Thread.sleep(forTimeInterval: 2) }
            XCTAssertEqual(there.count, 2)
        } else {
            remove.tap()
            XCTAssertTrue(add.waitForExistence(timeout: 150))
        }
        shot("pair-background")
    }
}
