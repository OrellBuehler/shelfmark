import AVFoundation
@testable import ShelfmarkReader
import XCTest

@MainActor
final class NarratorTests: XCTestCase {
    private let size = CGSize(width: 402, height: 874)
    private var heard: [Part] = []
    private var heardAt: [Date] = []
    private var shown: Page?

    private func book() throws -> EpubReader {
        let file = try XCTUnwrap(Bundle.module.url(forResource: "aloud", withExtension: "epub"))
        let screen = Screen(width: UInt32(size.width * 3), height: UInt32(size.height * 3), density: 3)
        return try EpubReader.open(path: file.path, screen: screen, style: paper)
    }

    private func wait(_ what: String, until done: @escaping () -> Bool) {
        let expectation = XCTNSPredicateExpectation(predicate: NSPredicate { _, _ in done() }, object: nil)
        expectation.expectationDescription = what
        wait(for: [expectation], timeout: 180)
    }

    private func show(_ reader: EpubReader) -> (PagesView, Narrator) {
        let view = PagesView(frame: CGRect(origin: .zero, size: size))
        view.traitOverrides.displayScale = 3
        view.onPage = { page, _ in self.shown = page }
        view.onError = { XCTFail("\($0)") }
        view.open(reader, style: paper)
        view.layoutIfNeeded()
        wait("the first page") { self.shown != nil }
        let narrator = Narrator(view: view)
        narrator.onError = { XCTFail("\($0)") }
        narrator.onChange = { part, isPlaying in
            guard let part, isPlaying else { return }
            self.heard.append(part)
            self.heardAt.append(Date())
        }
        return (view, narrator)
    }

    func testPlaysOpus() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("opus")
        defer { try? FileManager.default.removeItem(at: folder) }
        let path = try book().saveSound(path: "OPS/tone.opus", folder: folder.path, caf: true)
        XCTAssertTrue(path.hasSuffix(".caf"))
        let file = try AVAudioFile(forReading: URL(fileURLWithPath: path))
        XCTAssertEqual(Double(file.length) / file.fileFormat.sampleRate, 20, accuracy: 0.05)
        let buffer = try XCTUnwrap(AVAudioPCMBuffer(pcmFormat: file.processingFormat, frameCapacity: 48000))
        file.framePosition = file.length / 2
        try file.read(into: buffer, frameCount: 48000)
        let samples = try UnsafeBufferPointer(start: XCTUnwrap(buffer.floatChannelData)[0], count: Int(buffer.frameLength))
        XCTAssertGreaterThan(samples.max() ?? 0, 0.05)
        let waves = zip(samples, samples.dropFirst()).filter { $0 < 0 && $1 >= 0 }.count
        XCTAssertEqual(Double(waves) / Double(samples.count) * 48000, 440, accuracy: 5)
    }

    func testReadsAloud() throws {
        let (view, narrator) = try show(book())
        narrator.play()
        wait("the second chapter") { self.heard.last?.range.section == 1 }
        let times = zip(heardAt, heardAt.dropFirst()).map { $1.timeIntervalSince($0) }
        print("clips of 0.5 s took \(times) s")
        XCTAssertEqual(heard.filter { $0.range.section == 0 }.map(\.index), Array(0 ... 5))
        XCTAssertGreaterThan(times[1 ..< 6].reduce(0, +) / 5, 0.4)
        wait("the page of the second chapter") { self.shown?.section == 1 }
        let image = UIGraphicsImageRenderer(bounds: view.bounds).image { view.layer.render(in: $0.cgContext) }
        let attachment = XCTAttachment(image: image)
        attachment.name = "6-aloud"
        attachment.lifetime = .keepAlways
        add(attachment)

        narrator.speed = 2
        wait("three more parts") { (self.heard.last?.index ?? 0) >= 3 }
        let fast = heardAt[heardAt.count - 1].timeIntervalSince(heardAt[heardAt.count - 2])
        print("a clip of 2 s took \(fast) s at double speed")
        XCTAssertGreaterThan(fast, 0.6)
        XCTAssertEqual(narrator.player?.rate, 2)

        narrator.pause()
        XCTAssertFalse(narrator.isPlaying)
        view.speak(narrator.part, color: 0)
        view.go(to: "OPS/one.xhtml")
        wait("the first chapter") { self.shown?.section == 0 }
        heard = []
        narrator.play()
        wait("the first part again") { !self.heard.isEmpty }
        XCTAssertEqual(heard.first?.range.section, 0)
        XCTAssertEqual(heard.first?.index, 0)
        narrator.stop()
        XCTAssertNil(narrator.part)
        narrator.close()
    }

    func testPlaysSoundsInTheTextAndReadsWithAVoice() throws {
        let reader = try book()
        let (view, narrator) = show(reader)
        view.go(to: "OPS/three.xhtml")
        wait("the third chapter") { self.shown?.section == 2 }
        let control = try XCTUnwrap(reader.links(page: XCTUnwrap(shown)).first)
        view.tap(at: CGPoint(x: Double(control.x + control.width / 2) / 3, y: Double(control.y + control.height / 2) / 3))
        wait("the sound") { narrator.isPlaying }
        wait("the end of the sound") { !narrator.isPlaying }

        heard = []
        heardAt = []
        narrator.play()
        wait("the end of the text") { self.heard.count > 1 && !narrator.isPlaying }
        print("the voice read \(heard.map(\.text)) in \(zip(heardAt, heardAt.dropFirst()).map { $1.timeIntervalSince($0) }) s")
        XCTAssertEqual(heard.map(\.text).suffix(3), ["One short sentence.", "Now a tomato follows.", "The end."])
        narrator.close()
    }
}
