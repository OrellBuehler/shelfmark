import XCTest

final class ReaderTests: PhoneTests {
    func testABookIsFoundAndOpensWithoutAConnection() {
        let book = openLibrary()
        shot("library-1")
        button("Authors").tap()
        XCTAssertTrue(button("Ines Albrecht").waitForExistence(timeout: 10))
        shot("library-2-browse")
        app.segmentedControls.buttons["Saved"].tap()
        XCTAssertTrue(button("By the coast").waitForExistence(timeout: 10))
        button("By the coast").tap()
        XCTAssertTrue(button("The Salt Road").waitForExistence(timeout: 10))
        XCTAssertFalse(book.exists)
        shot("library-3-saved")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(button("By the coast").waitForExistence(timeout: 10))
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssertTrue(book.waitForExistence(timeout: 10))
        find("zund")
        XCTAssertTrue(book.waitForNonExistence(timeout: 10))
        XCTAssertTrue(button("Émile").waitForExistence(timeout: 10))
        shot("library-4-search")
        app.searchFields.firstMatch.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 4) + "alice\n")
        XCTAssertTrue(book.waitForExistence(timeout: 10))
        server("read")
        book.tap()
        XCTAssertTrue(text("Alice follows").waitForExistence(timeout: 10))
        XCTAssertTrue(button("Read on, 40%").waitForExistence(timeout: 10))
        XCTAssertTrue(text("Last read on Firefox on Linux").waitForExistence(timeout: 10))
        shot("library-5-book")
        app.buttons["Want to read"].tap()
        app.buttons["4 stars"].tap()
        Thread.sleep(forTimeInterval: 1)
        XCTAssertTrue(app.buttons["Want to read"].isSelected)
        shot("library-5-rated")
        app.buttons["Reading"].tap()
        app.swipeUp()
        if app.buttons["Download"].waitForExistence(timeout: 2) { app.buttons["Download"].tap() }
        XCTAssertTrue(app.buttons["Remove download"].waitForExistence(timeout: 30))
        app.buttons["Send"].tap()
        XCTAssertTrue(app.buttons["Don't send"].waitForExistence(timeout: 10))
        shot("library-5-send")
        app.buttons["Don't send"].tap()
        XCTAssertTrue(app.buttons["Don't send"].waitForNonExistence(timeout: 10))

        server("offline")
        app.terminate()
        app.launch()
        let notice = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "No connection")).firstMatch
        XCTAssertTrue(notice.waitForExistence(timeout: 60))
        shot("library-6-offline")
        app.tabBars.buttons["Library"].tap()
        openBook()
        shot("library-7-continued")
        showControls()
        server("online")
    }

    func testTimeReadIsShown() {
        openLibrary()
        app.tabBars.buttons["Insights"].tap()
        XCTAssertTrue(app.segmentedControls.buttons["Year"].waitForExistence(timeout: 10))
        shot("stats-1")
        app.segmentedControls.buttons["Year"].tap()
        shot("stats-1-year")
        if !text("of 20 pages").exists {
            app.buttons["Edit goals"].tap()
            XCTAssertTrue(app.steppers.firstMatch.waitForExistence(timeout: 10))
            app.steppers.element(boundBy: 1).buttons.element(boundBy: 1).tap()
            shot("stats-2-goals")
            app.buttons["Save"].tap()
        }
        XCTAssertTrue(text("of 20 pages").waitForExistence(timeout: 10))
        app.swipeUp()
        shot("stats-3-calendar")
        words()
    }

    func testBooksAreDiscoveredAndSent() {
        openLibrary()
        discover()
        devices()
    }

    func testPdfsAndComicsAreRead() {
        openLibrary()
        openBook("Harbour Walks", "Read on, 25%")
        XCTAssertTrue(text("Continued from Firefox on Linux").waitForExistence(timeout: 10))
        XCTAssertTrue(app.images["Page 3"].waitForExistence(timeout: 10))
        shot("pdf-1")
        turn()
        showControls()
        XCTAssertTrue(app.staticTexts["Page 4 of 12 · 33%"].waitForExistence(timeout: 10))
        if !app.buttons["Remove bookmark"].exists { app.buttons["Bookmark"].tap() }
        XCTAssertTrue(app.buttons["Remove bookmark"].waitForExistence(timeout: 10))
        skim("pdf-2-skim")
        app.buttons["Look at other pages"].tap()
        lookAhead("pdf-2-flip")
        app.buttons["Close the page previews"].tap()
        openLook()
        XCTAssertFalse(app.steppers.firstMatch.exists)
        app.buttons["Dark"].tap()
        shot("pdf-3-look")
        closeLook()
        app.buttons["Contents"].tap()
        XCTAssertTrue(button("Along the Breakwater").waitForExistence(timeout: 10))
        shot("pdf-4-contents")
        app.buttons["Highlights"].tap()
        Thread.sleep(forTimeInterval: 2)
        shot("pdf-5-bookmarks")
        let search = app.searchFields.firstMatch
        find("both lights")
        XCTAssertTrue(button("both lights").waitForExistence(timeout: 30))
        shot("pdf-6-found")
        button("both lights").tap()
        XCTAssertTrue(search.waitForNonExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 3)
        shot("pdf-7-match")
        showControls()
        app.buttons["Contents"].tap()
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        find(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 11))
        XCTAssertTrue(button("Along the Breakwater").waitForExistence(timeout: 10))
        button("Along the Breakwater").tap()
        XCTAssertTrue(search.waitForNonExistence(timeout: 10))
        turn()
        turn()
        XCTAssertTrue(app.images["Page 7"].waitForExistence(timeout: 10))
        shot("pdf-8-turned")
        app.images["Page 7"].pinch(withScale: 2.5, velocity: 2)
        Thread.sleep(forTimeInterval: 2)
        shot("pdf-9-zoom")
        turn()
        showControls()
        XCTAssertTrue(app.staticTexts["Page 8 of 12 · 67%"].waitForExistence(timeout: 10))
        app.buttons["Back to books"].tap()
        XCTAssertTrue(button("Read on, 67%").waitForExistence(timeout: 30))
        app.navigationBars.buttons.firstMatch.tap()

        openBook("The Lighthouse Cat", "Read")
        XCTAssertTrue(app.images["Page 1"].waitForExistence(timeout: 10))
        (1 ... 4).forEach { _ in turn() }
        XCTAssertTrue(app.images["Page 5"].waitForExistence(timeout: 10))
        shot("comic-1")
        app.swipeLeft()
        XCTAssertTrue(app.images["Page 6"].waitForExistence(timeout: 10))
        showControls()
        XCTAssertTrue(app.staticTexts["Page 6 of 8 · 75%"].waitForExistence(timeout: 10))
        shot("comic-2-controls")
        app.buttons["Look at other pages"].tap()
        lookAhead("comic-3-flip")
        app.buttons["Close the page previews"].tap()
        openLook()
        app.buttons["Auto"].tap()
        closeLook()
        app.buttons["Back to books"].tap()
        XCTAssertTrue(button("Read on, 75%").waitForExistence(timeout: 30))
    }

    func testNotesAndOtherPagesAreSeenInPlace() {
        openLibrary()
        openBook("The Salt Road", "Read")
        let note = app.buttons["Go to the note"]
        openNote()
        shot("note-1")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)).tap()
        XCTAssertTrue(note.waitForNonExistence(timeout: 10))
        openNote()
        note.tap()
        XCTAssertTrue(note.waitForNonExistence(timeout: 10))
        XCTAssertTrue(text("Footnotes are shown without leaving the page.").waitForExistence(timeout: 10))
        shot("note-2-end")
        needControls()
        back().tap()
        XCTAssertTrue(text("began with a footnote").waitForExistence(timeout: 10))

        needControls()
        let start = page()
        app.buttons["Look at other pages"].tap()
        lookAhead("flip-1")
        back().tap()
        XCTAssertTrue(app.buttons["Contents"].waitForNonExistence(timeout: 10))
        let middle = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.75)).press(forDuration: 0.05, thenDragTo: middle)
        lookAhead("flip-2")
        middle.tap()
        XCTAssertTrue(app.buttons["Contents"].waitForNonExistence(timeout: 10))
        shot("flip-3-opened")
        needControls()
        let opened = page()
        XCTAssertNotEqual(opened, start)
        app.buttons["Look at other pages"].tap()
        let leaf = app.buttons[opened.components(separatedBy: " of").first ?? ""]
        XCTAssertTrue(leaf.waitForExistence(timeout: 10))
        shot("flip-3-again")
        XCTAssertEqual(leaf.frame.midX, app.frame.midX, accuracy: 20)
        app.buttons["Close the page previews"].tap()
        back().tap()

        scroll()
        openNote()
        shot("note-3-scrolling")
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.9)).tap()
        XCTAssertTrue(note.waitForNonExistence(timeout: 10))
        needControls()
        app.buttons["Look at other pages"].tap()
        lookAhead("flip-4-scrolling")
        app.buttons["Close the page previews"].tap()
        XCTAssertTrue(app.buttons["Look at other pages"].waitForExistence(timeout: 10))
        scroll()
    }

    private func openNote() {
        let line = text("began with a footnote")
        XCTAssertTrue(line.waitForExistence(timeout: 10))
        let y = line.frame.minY + 16
        let note = app.buttons["Go to the note"]
        for x in [190, 232, 202, 220, 178, 244, 208, 256] {
            app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: CGFloat(x), dy: y)).tap()
            if note.waitForExistence(timeout: 3) { break }
        }
        if !note.exists { shot("no-note") }
        XCTAssertTrue(note.exists)
        XCTAssertTrue(text("Footnotes are shown without leaving the page.").exists)
    }

    private func lookAhead(_ name: String) {
        XCTAssertTrue(app.buttons["Close the page previews"].waitForExistence(timeout: 10))
        shot(name)
        for _ in 0 ..< 3 {
            app.swipeLeft()
            Thread.sleep(forTimeInterval: 1)
        }
        XCTAssertTrue(back().waitForExistence(timeout: 10))
        shot("\(name)-ahead")
    }

    private func back() -> XCUIElement {
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Back to ' AND label != 'Back to books'")).firstMatch
    }

    private func needControls() {
        if !app.buttons["Contents"].exists { showControls() }
    }

    private func scroll() {
        needControls()
        openLook()
        let row = app.switches["Scroll instead of turning pages"]
        reach(row)
        row.switches.firstMatch.tap()
        closeLook()
    }

    func testAnAudiobookPlaysInTheBackground() {
        openLibrary()
        app.segmentedControls.buttons["Audiobooks"].tap()
        XCTAssertTrue(button("Alice's Adventures").waitForNonExistence(timeout: 10))
        shot("audio-1-library")
        button("Songs of the Estuary").tap()
        XCTAssertTrue(button("Listen").waitForExistence(timeout: 10))
        button("Listen").tap()
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 30))
        shot("audio-2-book")
        button("Songs of the Estuary, Songs").tap()
        XCTAssertTrue(button("Speed").waitForExistence(timeout: 10))
        button("Speed").tap()
        app.buttons["1.5×"].tap()
        XCTAssertTrue(app.staticTexts["Songs of the Estuary 2"].waitForExistence(timeout: 60))
        last("Pause").tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 10))
        shot("audio-3-player")
        app.buttons["Speed 1.5×"].tap()
        app.buttons["1×"].tap()
        app.buttons["Contents"].tap()
        let first = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Songs of the Estuary 1")).firstMatch
        XCTAssertTrue(first.waitForExistence(timeout: 10))
        shot("audio-4-chapters")
        first.tap()
        XCTAssertTrue(first.waitForNonExistence(timeout: 10))
        last("Play").tap()
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 10))
        let before = heard()
        XCUIDevice.shared.press(.home)
        Thread.sleep(forTimeInterval: 12)
        app.activate()
        XCTAssertTrue(app.buttons["Contents"].waitForExistence(timeout: 10))
        XCTAssertGreaterThan(heard(), before + 10)
        last("Pause").tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 10))
        shot("audio-5-paused")
        app.buttons["Previous chapter"].tap()
        app.buttons["Bookmarks"].tap()
        XCTAssertTrue(button("Add bookmark").waitForExistence(timeout: 10))
        button("Add bookmark").tap()
        XCTAssertTrue(app.buttons["Remove bookmark at 0:00"].waitForExistence(timeout: 10))
        shot("audio-5-bookmarks")
        app.buttons["Remove bookmark at 0:00"].tap()
        XCTAssertTrue(app.buttons["Remove bookmark at 0:00"].waitForNonExistence(timeout: 10))
        button("Songs of the Estuary 1, 0:20").tap()
        XCTAssertTrue(button("Add bookmark").waitForNonExistence(timeout: 10))
        XCTAssertEqual(heard(), 20)
        app.buttons["Close"].tap()
        XCTAssertTrue(app.buttons["Contents"].waitForNonExistence(timeout: 10))
        button("Download audiobook").tap()
        XCTAssertTrue(app.buttons["Remove download"].waitForExistence(timeout: 30))
        app.buttons["Stop listening"].tap()

        server("offline")
        button("Listen").tap()
        XCTAssertTrue(app.buttons["Pause"].waitForExistence(timeout: 30))
        shot("audio-6-offline")
        app.buttons["Pause"].tap()
        XCTAssertTrue(app.buttons["Play"].waitForExistence(timeout: 10))
        server("online")
    }

    func testABookIsEdited() {
        openLibrary()
        button("A Distant Almanac").tap()
        XCTAssertTrue(app.buttons["Edit"].waitForExistence(timeout: 10))
        app.buttons["Edit"].tap()
        XCTAssertTrue(app.buttons["Find details online"].waitForExistence(timeout: 10))
        shot("edit-1-form")
        app.buttons["Find details online"].tap()
        XCTAssertTrue(button("The Almanac of Distant Places").waitForExistence(timeout: 10))
        shot("edit-2-matches")
        button("Marek Lund & Ada Birk").tap()
        XCTAssertTrue(app.buttons["Use (7)"].waitForExistence(timeout: 10))
        shot("edit-3-offers")
        app.buttons["Use (7)"].tap()
        XCTAssertTrue(app.buttons["Save"].waitForExistence(timeout: 10))
        shot("edit-4-taken")
        app.buttons["Save"].tap()
        XCTAssertTrue(text("Kittiwake Press").waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Save"].waitForNonExistence(timeout: 10))
        shot("edit-5-saved")
    }

    func testABookIsAddedAndDeleted() throws {
        openLibrary()
        let file = URL.temporaryDirectory.appending(path: "Tom & Huck.epub")
        try Data("words".utf8).write(to: file)
        app.open(file)
        XCTAssertTrue(text("1 book added").waitForExistence(timeout: 30))
        shot("add-1")
        button("Tom & Huck").tap()
        XCTAssertTrue(app.buttons["Edit"].waitForExistence(timeout: 10))
        app.buttons["Edit"].tap()
        XCTAssertTrue(app.buttons["Find details online"].waitForExistence(timeout: 10))
        let delete = app.buttons["Delete book"]
        for _ in 0 ..< 8 where !delete.exists || !delete.isHittable { app.swipeUp() }
        shot("add-2-delete")
        delete.tap()
        XCTAssertTrue(app.alerts.buttons["Delete"].waitForExistence(timeout: 10))
        app.alerts.buttons["Delete"].tap()
        XCTAssertTrue(button("Alice's Adventures").waitForExistence(timeout: 10))
        XCTAssertTrue(button("Tom & Huck").waitForNonExistence(timeout: 10))
    }

    func testTheServerIsManaged() {
        server("fresh")
        openLibrary()
        app.tabBars.buttons["Home"].tap()
        app.buttons["Settings"].tap()
        XCTAssertTrue(button("Appearance").waitForExistence(timeout: 10))
        shot("settings-1")
        reach(text("Your server is older than the app"))
        shot("settings-versions")
        reach(button("Users"))
        button("Users").tap()
        XCTAssertTrue(text("Member · Disabled").waitForExistence(timeout: 10))
        app.switches["Can sign in"].switches.firstMatch.tap()
        XCTAssertTrue(text("Member · Disabled").waitForNonExistence(timeout: 10))
        app.buttons["Add a user"].tap()
        XCTAssertTrue(app.textFields["Name"].waitForExistence(timeout: 10))
        app.textFields["Name"].tap()
        app.textFields["Name"].typeText("noah")
        fill(["Password", "Repeat password"], "a longer password")
        shot("settings-2-add")
        app.buttons["Save"].tap()
        XCTAssertTrue(app.staticTexts["noah"].waitForExistence(timeout: 10))
        shot("settings-3-users")
        app.navigationBars["Users"].buttons.firstMatch.tap()

        XCTAssertTrue(button("Audiobook folders").waitForExistence(timeout: 10))
        button("Audiobook folders").tap()
        XCTAssertTrue(app.buttons["Scan all"].waitForExistence(timeout: 10))
        app.buttons["Add a folder"].tap()
        XCTAssertTrue(app.buttons["Use an existing folder"].waitForExistence(timeout: 10))
        app.buttons["Use an existing folder"].tap()
        XCTAssertTrue(button("/srv/media").waitForExistence(timeout: 10))
        button("/srv/media").tap()
        XCTAssertTrue(app.buttons["Folder above"].waitForExistence(timeout: 10))
        shot("settings-4-folder")
        app.buttons["Use this folder"].tap()
        XCTAssertTrue(text("2 audiobooks, 1 new").waitForExistence(timeout: 30))
        shot("settings-5-folders")
        app.navigationBars["Audiobook folders"].buttons.firstMatch.tap()

        XCTAssertTrue(button("Audible").waitForExistence(timeout: 10))
        button("Audible").tap()
        XCTAssertTrue(app.buttons["Sign in"].waitForExistence(timeout: 10))
        app.buttons["Sign in"].tap()
        let page = app.navigationBars["www.amazon.com"]
        XCTAssertTrue(page.waitForExistence(timeout: 30))
        shot("settings-6-sign-in")
        page.buttons["Cancel"].tap()
        XCTAssertTrue(page.waitForNonExistence(timeout: 10))
        server("connect")
        app.navigationBars["Audible"].buttons.firstMatch.tap()
        XCTAssertTrue(button("Audible").waitForExistence(timeout: 10))
        button("Audible").tap()
        XCTAssertTrue(app.buttons["Sync now"].waitForExistence(timeout: 10))
        app.buttons["Sync now"].tap()
        XCTAssertTrue(text("14 titles, 2 new").waitForExistence(timeout: 30))
        XCTAssertTrue(button("Add audiobooks (2)").waitForExistence(timeout: 30))
        button("Add audiobooks (2)").tap()
        XCTAssertTrue(text("The Winter Ferry").waitForExistence(timeout: 10))
        app.buttons["Add"].firstMatch.tap()
        XCTAssertTrue(text("1 audiobook added to your library").waitForExistence(timeout: 30))
        shot("settings-7-added")
    }

    private func fill(_ names: [String], _ words: String) {
        let erase = String(repeating: XCUIKeyboardKey.delete.rawValue, count: words.count)
        for _ in 0 ..< 3 {
            for name in names {
                let field = app.secureTextFields[name]
                if (field.value as? String)?.count == words.count { continue }
                field.tap()
                field.typeText(erase + words)
            }
        }
    }

    private func heard() -> Int {
        let clock = app.staticTexts.matching(NSPredicate(format: "label MATCHES %@", "[0-9]+:[0-9]+")).firstMatch
        XCTAssertTrue(clock.waitForExistence(timeout: 10))
        return clock.label.split(separator: ":").reduce(0) { $0 * 60 + (Int($1) ?? 0) }
    }

    private func last(_ label: String) -> XCUIElement {
        let found = app.buttons.matching(identifier: label)
        return found.element(boundBy: max(found.count - 1, 0))
    }

    private func turn() {
        app.coordinate(withNormalizedOffset: CGVector(dx: 0.9, dy: 0.5)).tap()
        Thread.sleep(forTimeInterval: 1)
    }

    private func openBook(_ title: String, _ read: String) {
        let book = button(title)
        reveal(book)
        book.tap()
        let read = button(read)
        XCTAssertTrue(read.waitForExistence(timeout: 10))
        read.tap()
        waitUntilGone(read)
        closeGuide()
    }

    private func words() {
        reveal(button("to practise"))
        button("to practise").tap()
        XCTAssertTrue(button("hookah").waitForExistence(timeout: 10))
        shot("words-1")
        let start = button("Practise ")
        let count = Int(start.label.filter(\.isNumber)) ?? 0
        start.tap()
        XCTAssertTrue(app.buttons["Got it"].waitForExistence(timeout: 10))
        shot("words-2-practice")
        for _ in 0 ..< count { app.buttons["Got it"].tap() }
        XCTAssertTrue(text("Nothing to practise now").waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["Got it"].waitForNonExistence(timeout: 10))
    }

    private func discover() {
        app.tabBars.buttons["Discover"].tap()
        XCTAssertTrue(app.staticTexts["Next in your series"].waitForExistence(timeout: 10))
        XCTAssertTrue(button("Through the Looking-Glass").waitForExistence(timeout: 10))
        shot("discover-1")
        app.segmentedControls.buttons["Wishlist"].tap()
        XCTAssertTrue(button("Glass Harbour").waitForExistence(timeout: 10))
        button("Glass Harbour").tap()
        XCTAssertTrue(text("lighthouse").waitForExistence(timeout: 10))
        shot("discover-2-tip")
        app.buttons["Not interested"].tap()
        XCTAssertTrue(app.buttons["Suggest again"].waitForExistence(timeout: 10))
        app.buttons["Done"].tap()
        XCTAssertTrue(app.buttons["Done"].waitForNonExistence(timeout: 10))
        XCTAssertTrue(text("These are left out").exists)
        shot("discover-3-wishlist")
        find("carroll\n")
        XCTAssertTrue(button("Glass Harbour").waitForNonExistence(timeout: 10))
        XCTAssertTrue(button("Through the Looking-Glass").waitForExistence(timeout: 10))
        shot("discover-4-search")
        button("Through the Looking-Glass").tap()
        XCTAssertTrue(app.buttons["Add to library"].waitForExistence(timeout: 10))
        app.buttons["Add to library"].tap()
        XCTAssertTrue(app.buttons["Show in your library"].waitForExistence(timeout: 10))
        app.buttons["Show in your library"].tap()
        XCTAssertTrue(text("Alice follows").waitForExistence(timeout: 10))
    }

    private func devices() {
        app.tabBars.buttons["Devices"].tap()
        XCTAssertTrue(app.staticTexts["Paperwhite"].waitForExistence(timeout: 10))
        shot("devices-1")
        app.buttons["Don't send"].tap()
        XCTAssertTrue(app.buttons["Don't send"].waitForNonExistence(timeout: 10))
        button("2 files on the device").tap()
        XCTAssertTrue(text("washing-machine.pdf").waitForExistence(timeout: 10))
        text("washing-machine.pdf").tap()
        XCTAssertTrue(app.buttons["Remove (1)"].waitForExistence(timeout: 10))
        app.buttons["Remove (1)"].tap()
        XCTAssertTrue(app.alerts.buttons["Remove"].waitForExistence(timeout: 10))
        shot("devices-2-remove")
        app.alerts.buttons["Remove"].tap()
        XCTAssertTrue(text("Will be removed at the next sync").waitForExistence(timeout: 10))
        shot("devices-3-files")
        app.navigationBars["Files on the device"].buttons.firstMatch.tap()
        XCTAssertTrue(button("Show all 3 sent books").waitForExistence(timeout: 10))
        button("Show all 3 sent books").tap()
        XCTAssertTrue(app.staticTexts["The Salt Road"].waitForExistence(timeout: 10))
        shot("devices-4-sent")
        find("albrecht orchard")
        XCTAssertTrue(app.staticTexts["The Salt Road"].waitForNonExistence(timeout: 10))
        XCTAssertTrue(app.staticTexts["The Quiet Orchard"].exists)
        shot("devices-5-sent-search")
    }

    func testABookIsRead() {
        openLibrary()
        openBook()
        showControls()
        shot("read-2-controls")
        openLook()
        app.buttons["Sepia"].tap()
        reach(app.buttons["1.5"])
        app.buttons["1.5"].tap()
        shot("read-3-look")
        let footer = text("Page number")
        reach(footer)
        footer.tap()
        closeLook()
        turnPages()
        app.buttons["Contents"].tap()
        let chapter = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "CHAPTER II.")).firstMatch
        scrollUp(to: chapter)
        chapter.tap()
        XCTAssertTrue(chapter.waitForNonExistence(timeout: 10))
        let heading = NSPredicate(format: "label CONTAINS %@", "Pool of Tears")
        _ = app.staticTexts.matching(heading).firstMatch.waitForExistence(timeout: 60)
        shot("read-5-chapter")
        showControls()
        let moved = expectation(for: NSPredicate(format: "value != %@", "0%"), evaluatedWith: app.sliders.firstMatch)
        wait(for: [moved], timeout: 60)
        app.buttons["Reading timer"].tap()
        XCTAssertTrue(app.buttons["End of chapter"].waitForExistence(timeout: 10))
        shot("read-6-timer")
        app.buttons["End of chapter"].tap()
        let back = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "Back to page")).firstMatch
        XCTAssertTrue(back.waitForExistence(timeout: 10))
        shot("read-7-controls")
        skim("read-8-skim")
        app.buttons["Contents"].tap()
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        find("gryphon")
        XCTAssertTrue(button("upon a Gryphon").waitForExistence(timeout: 60))
        shot("read-9-found")
        button("upon a Gryphon").tap()
        XCTAssertTrue(search.waitForNonExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 3)
        shot("read-91-match")
        highlight()
        leaveOut()
        turnByItself()
        app.buttons["Back to books"].tap()
        XCTAssertTrue(app.buttons["Back to books"].waitForNonExistence(timeout: 30))
        XCTAssertTrue(button("Read on").waitForExistence(timeout: 10))
        shot("read-98-progress")
        lookUp()
    }

    private func turnPages() {
        let start = page()
        XCTAssertNotEqual(page(after: 0.9), start)
        XCTAssertEqual(page(after: 0.1), start)
        turnOnBothEdges()
        XCTAssertNotEqual(page(after: 0.1), start)
        turnOnBothEdges()
    }

    private func turnOnBothEdges() {
        openLook()
        let edges = app.switches["Next page on both edges"]
        reach(edges)
        edges.switches.firstMatch.tap()
        shot("read-4-edges")
        closeLook()
    }

    private func page(after side: Double? = nil) -> String {
        if let side {
            app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)).tap()
            XCTAssertTrue(app.buttons["Contents"].waitForNonExistence(timeout: 10))
            for _ in 0 ..< 8 { app.coordinate(withNormalizedOffset: CGVector(dx: side, dy: 0.5)).tap() }
            Thread.sleep(forTimeInterval: 2)
            showControls()
        }
        return app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "Page ")).firstMatch.label
    }

    private func lookUp() {
        let read = button("Read on")
        read.tap()
        waitUntilGone(read)
        Thread.sleep(forTimeInterval: 5)
        XCTAssertNotNil(hold())
        app.buttons["Look up"].tap()
        XCTAssertTrue(app.buttons["Dictionary"].waitForExistence(timeout: 10))
        app.buttons["Dictionary"].tap()
        Thread.sleep(forTimeInterval: 3)
        shot("read-99-dictionary")
        app.terminate()
        app.launch()
        XCTAssertTrue(app.tabBars.buttons["Insights"].waitForExistence(timeout: 60))
        app.tabBars.buttons["Insights"].tap()
        reveal(button("words looked up"))
        button("words looked up").tap()
        XCTAssertTrue(button("hookah").waitForExistence(timeout: 10))
        shot("read-99-words")
    }

    private func find(_ text: String) {
        let search = app.searchFields.firstMatch
        for _ in 0 ..< 5 {
            search.tap()
            if app.keyboards.firstMatch.waitForExistence(timeout: 20) { break }
        }
        search.typeText(text)
    }

    private func hold() -> XCUICoordinate? {
        [0.35, 0.3, 0.4, 0.25].map { app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: $0)) }.first { spot in
            spot.press(forDuration: 1.5)
            return app.buttons["Green"].waitForExistence(timeout: 10)
        }
    }

    private func highlight() {
        let held = hold()
        shot("read-92-selected")
        guard let held else { return XCTFail("No text was selected") }
        ink()
        ink(held)
        shot("read-93-again")
        let mark = open(held)
        app.buttons["Remove"].tap()
        XCTAssertTrue(app.buttons["Remove"].waitForNonExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 2)
        mark.tap()
        XCTAssertTrue(app.buttons["Contents"].waitForExistence(timeout: 10))
        mark.tap()
        XCTAssertTrue(app.buttons["Contents"].waitForNonExistence(timeout: 10))
        ink(held)
        shot("read-93-highlight")
        open(held)
        app.buttons["Share"].tap()
        XCTAssertTrue(app.buttons["Picture"].waitForExistence(timeout: 20))
        shot("read-93-share")
        app.navigationBars["Share"].buttons["Done"].tap()
        XCTAssertTrue(app.buttons["Picture"].waitForNonExistence(timeout: 10))
        let note = app.textFields.firstMatch.exists ? app.textFields.firstMatch : app.textViews.firstMatch
        note.tap()
        note.typeText("Ask the Gryphon")
        shot("read-94-note")
        app.buttons["Done"].tap()
        XCTAssertTrue(app.buttons["Remove"].waitForNonExistence(timeout: 10))
        showControls()
        if !app.buttons["Remove bookmark"].exists { app.buttons["Bookmark"].tap() }
        XCTAssertTrue(app.buttons["Remove bookmark"].waitForExistence(timeout: 10))
        app.buttons["Contents"].tap()
        XCTAssertTrue(app.buttons["Highlights"].waitForExistence(timeout: 10))
        app.buttons["Highlights"].tap()
        XCTAssertTrue(button("Ask the Gryphon").waitForExistence(timeout: 10))
        XCTAssertTrue(button("Mind the baby.").exists)
        shot("read-95-highlights")
        button("Ask the Gryphon").tap()
        XCTAssertTrue(app.buttons["Highlights"].waitForNonExistence(timeout: 10))
    }

    private func ink(_ held: XCUICoordinate? = nil) {
        held?.press(forDuration: 1.5)
        XCTAssertTrue(app.buttons["Green"].waitForExistence(timeout: 10))
        app.buttons["Green"].tap()
        XCTAssertTrue(app.buttons["Green"].waitForNonExistence(timeout: 10))
        Thread.sleep(forTimeInterval: 2)
    }

    @discardableResult private func open(_ held: XCUICoordinate) -> XCUICoordinate {
        let spots = [0.0, 8, -8].map { held.withOffset(CGVector(dx: 0, dy: $0)) }
        let found = spots.first { spot in
            spot.tap()
            return app.buttons["Remove"].waitForExistence(timeout: 10)
        }
        XCTAssertNotNil(found)
        return found ?? held
    }

    private func leaveOut() {
        showControls()
        app.buttons["Contents"].tap()
        XCTAssertTrue(app.buttons["Leave sections out"].waitForExistence(timeout: 10))
        app.buttons["Leave sections out"].tap()
        let last = app.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", "CHAPTER XII.")).firstMatch
        XCTAssertTrue(last.waitForExistence(timeout: 10))
        (1 ... 3).forEach { _ in app.swipeUp() }
        for section in [last, button("THE FULL PROJECT GUTENBERG")] {
            if section.isSelected { section.tap() }
            Thread.sleep(forTimeInterval: 1)
            XCTAssertFalse(section.isSelected)
        }
        shot("read-96-sections")
        app.navigationBars.buttons["Done"].tap()
        app.navigationBars.firstMatch.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.5))
            .press(forDuration: 0.1, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.1, dy: 0.99)))
        XCTAssertTrue(last.waitForNonExistence(timeout: 10))
        let pages = app.staticTexts.matching(NSPredicate(format: "label MATCHES %@", "Page [0-9]+ of 1[0-9][0-9] .*")).firstMatch
        XCTAssertTrue(pages.waitForExistence(timeout: 10))
    }

    private func turnByItself() {
        let page = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH %@", "Page ")).firstMatch
        let before = page.label
        app.buttons["Reading timer"].tap()
        let menu = button("Turn pages automatically")
        XCTAssertTrue(menu.waitForExistence(timeout: 10))
        menu.tap()
        XCTAssertTrue(app.buttons["After 15 s"].waitForExistence(timeout: 10))
        shot("read-97-timer")
        app.buttons["After 15 s"].tap()
        XCTAssertTrue(app.buttons["Stop"].waitForExistence(timeout: 5))
        shot("read-97-turns")
        Thread.sleep(forTimeInterval: 50)
        showControls()
        shot("read-97-turned")
        XCTAssertNotEqual(page.label, before)
        app.buttons["Stop automatic page turning"].tap()
        XCTAssertTrue(app.buttons["Stop automatic page turning"].waitForNonExistence(timeout: 10))
    }

    private func scrollUp(to row: XCUIElement) {
        let search = app.searchFields.firstMatch
        XCTAssertTrue(search.waitForExistence(timeout: 10))
        for _ in 0 ..< 5 where !row.exists || row.frame.minY < search.frame.maxY { app.swipeDown() }
        XCTAssertTrue(row.exists)
    }

    private func skim(_ name: String) {
        let slider = app.sliders.firstMatch
        let taken = expectation(description: name)
        DispatchQueue.global().asyncAfter(deadline: .now() + 8) {
            let picture = XCUIScreen.main.screenshot()
            DispatchQueue.main.async {
                self.keep(picture, name)
                taken.fulfill()
            }
        }
        let start = slider.coordinate(withNormalizedOffset: CGVector(dx: 0.2, dy: 0.5))
        let end = slider.coordinate(withNormalizedOffset: CGVector(dx: 0.75, dy: 0.5))
        start.press(forDuration: 0.1, thenDragTo: end, withVelocity: .default, thenHoldForDuration: 10)
        wait(for: [taken], timeout: 60)
    }
}
