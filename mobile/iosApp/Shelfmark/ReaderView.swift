import Shared
import SwiftUI

private let saving = DispatchQueue(label: "app.shelfmark.saving", qos: .utility)

struct ReaderView<Pages: ReaderPages>: View {
    let shelf: Shelf
    let book: Book
    let onReopen: () -> Void
    @ObservedObject var engine: Pages
    @Environment(\.dismiss) private var dismiss
    @StateObject private var clock = FrameClock()
    @State private var look: Look
    @State private var controls = false
    @State private var showsContents = false
    @State private var showsLook = false
    @State private var switched = false
    @State private var testing = false
    @State private var showsReport = false
    @State private var report: PageTurnReport?

    init(shelf: Shelf, book: Book, engine: Pages, onReopen: @escaping () -> Void) {
        self.shelf = shelf
        self.book = book
        self.onReopen = onReopen
        self.engine = engine
        _look = State(initialValue: shelf.look())
    }

    var body: some View {
        Page(controller: engine.controller)
            .ignoresSafeArea()
            .background(Color(argb: look.paper.background).ignoresSafeArea())
            .overlay(alignment: .top) { if controls, !testing { top } }
            .overlay(alignment: .bottom) { if controls, !testing { bottom } }
            .animation(.easeOut(duration: 0.15), value: controls)
            .statusBarHidden(!controls)
            .persistentSystemOverlays(controls ? .automatic : .hidden)
            .preferredColorScheme(look.paper == .dark ? .dark : .light)
            .onAppear { engine.onMiddleTap = { controls.toggle() } }
            .onChange(of: engine.place) { _, place in
                if let place, !testing { save(place) }
            }
            .sheet(isPresented: $showsContents) { contents }
            .sheet(isPresented: $showsLook, onDismiss: { if switched { onReopen() } }) {
                lookSettings.presentationDetents([.medium])
            }
            .alert("Test page turns", isPresented: $showsReport) {
                Button("Close") {}
            } message: {
                Text(report?.text ?? "The test could not turn any pages.")
            }
    }

    private var top: some View {
        HStack(spacing: 20) {
            Button("Back to books", systemImage: "chevron.left") { dismiss() }
            Text(book.title)
                .font(.headline)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Test page turns", systemImage: "gauge.with.dots.needle.67percent", action: test)
            Button("Look", systemImage: "textformat.size") { showsLook = true }
            Button("Contents", systemImage: "list.bullet") { showsContents = true }
        }
        .labelStyle(.iconOnly)
        .padding()
        .background(.bar)
    }

    private var bottom: some View {
        let progress = engine.place?.totalProgression ?? 0
        return HStack(spacing: 16) {
            ProgressView(value: progress)
            Text(progress, format: .percent.precision(.fractionLength(0)))
                .monospacedDigit()
        }
        .padding()
        .background(.bar)
    }

    private var contents: some View {
        List(Array(engine.chapters.enumerated()), id: \.offset) { _, chapter in
            Button(chapter.title) {
                engine.goTo(chapter: chapter)
                showsContents = false
                controls = false
            }
            .padding(.leading, CGFloat(chapter.level) * 16)
        }
    }

    private var lookSettings: some View {
        Form {
            Stepper {
                LabeledContent("Text size", value: look.size, format: .percent.precision(.fractionLength(0)))
            } onIncrement: {
                change(look.larger())
            } onDecrement: {
                change(look.smaller())
            }
            Picker("Paper", selection: binding(\.paper) { look, paper in look.with(paper: paper) }) {
                Text("Light").tag(Paper.light)
                Text("Sepia").tag(Paper.sepia)
                Text("Dark").tag(Paper.dark)
            }
            .pickerStyle(.segmented)
            Toggle("Serif font", isOn: binding(\.serif) { look, serif in look.with(serif: serif) })
            Toggle("Slide pages", isOn: binding(\.slide) { look, slide in look.with(slide: slide) })
            Picker("Reader", selection: binding(\.engine) { look, engine in look.with(engine: engine) }) {
                Text("Readium").tag(Engine.readium)
                Text("Rust").tag(Engine.rust)
            }
            .pickerStyle(.segmented)
        }
    }

    private func binding<Value>(_ value: KeyPath<Look, Value>, set: @escaping (Look, Value) -> Look) -> Binding<Value> {
        Binding(get: { look[keyPath: value] }, set: { change(set(look, $0)) })
    }

    private func change(_ next: Look) {
        switched = next.engine != look.engine
        look = next
        shelf.saveLook(look: next)
        if switched {
            showsLook = false
        } else {
            engine.apply(look: next)
        }
    }

    private func save(_ place: Place) {
        let (shelf, book) = (shelf, book)
        saving.async { shelf.savePlace(book: book, place: place) }
    }

    private func test() {
        testing = true
        clock.start()
        PageTurnTest(engine: engine, meter: clock.meter).start { result in
            clock.stop()
            testing = false
            report = result
            showsReport = true
        }
    }
}

private struct Page: UIViewControllerRepresentable {
    let controller: UIViewController

    func makeUIViewController(context _: Context) -> UIViewController { controller }

    func updateUIViewController(_: UIViewController, context _: Context) {}
}

private final class FrameClock: NSObject, ObservableObject {
    let meter = FrameMeter()
    private var link: CADisplayLink?

    func start() {
        let fastest = Float(UIScreen.main.maximumFramesPerSecond)
        let link = CADisplayLink(target: self, selector: #selector(tick))
        link.preferredFrameRateRange = CAFrameRateRange(minimum: fastest, maximum: fastest, preferred: fastest)
        link.add(to: .main, forMode: .common)
        self.link = link
    }

    func stop() {
        link?.invalidate()
        link = nil
    }

    @objc private func tick(_ link: CADisplayLink) {
        meter.frame(at: link.timestamp, interval: link.targetTimestamp - link.timestamp)
    }
}

private extension Look {
    func with(paper: Paper? = nil, serif: Bool? = nil, slide: Bool? = nil, engine: Engine? = nil) -> Look {
        doCopy(
            size: size,
            paper: paper ?? self.paper,
            serif: serif ?? self.serif,
            slide: slide ?? self.slide,
            engine: engine ?? self.engine
        )
    }
}

private extension PageTurnReport {
    var text: String {
        """
        Pages turned: \(turns)
        Lost taps: \(lostTaps?.stringValue ?? "not measured")
        Tap to new page: \(turnMilliseconds) ms
        Missed frames: \(missedFrames) of \(frames)
        Longest frame: \(longestFrameMilliseconds) ms
        """
    }
}
