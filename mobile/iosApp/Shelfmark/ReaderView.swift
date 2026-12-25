import Shared
import SwiftUI

struct ReaderView<Pages: ReaderPages>: View {
    let model: Model
    let book: Book
    let onReopen: () -> Void
    @ObservedObject var engine: Pages
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @StateObject private var clock = FrameClock()
    @State private var look: Look
    @State private var reading: Reading
    @State private var known: Spot?
    @State private var follows: Follow?
    @State private var controls = false
    @State private var showsContents = false
    @State private var showsLook = false
    @State private var switched = false
    @State private var testing = false
    @State private var showsReport = false
    @State private var report: PageTurnReport?

    init(model: Model, book: Book, engine: Pages, onReopen: @escaping () -> Void) {
        self.model = model
        self.book = book
        self.onReopen = onReopen
        self.engine = engine
        let spot = model.spots[KotlinLong(value: book.id)]
        _look = State(initialValue: model.library.shelf.look())
        _reading = State(initialValue: model.catalog.reading(id: book.id))
        _known = State(initialValue: spot)
        _follows = State(initialValue: spot?.device.map { Follow(device: $0, back: spot?.back) })
    }

    var body: some View {
        Page(controller: engine.controller)
            .ignoresSafeArea()
            .background(Color(argb: look.paper.background).ignoresSafeArea())
            .overlay(alignment: .top) { if controls, !testing { top } }
            .overlay(alignment: .bottom) { if controls, !testing { bottom } }
            .overlay(alignment: .bottom) { if let follows { notice(follows) } }
            .animation(.easeOut(duration: 0.15), value: controls)
            .statusBarHidden(!controls)
            .persistentSystemOverlays(controls ? .automatic : .hidden)
            .preferredColorScheme(look.paper == .dark ? .dark : .light)
            .onAppear { engine.onMiddleTap = { controls.toggle() } }
            .onDisappear(perform: leave)
            .onChange(of: phase, initial: true) { _, phase in
                if phase == .active { enter() }
                if phase == .background { leave() }
            }
            .onChange(of: engine.place) { _, place in
                if let place, !testing { reading.reached(next: place) }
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
        model.library.shelf.saveLook(look: next)
        if switched {
            showsLook = false
        } else {
            engine.apply(look: next)
        }
    }

    private func enter() {
        reading.resume()
        Task {
            guard let spot = try? await model.catalog.newer(id: book.id, known: known) else { return }
            let back = engine.place
            known = spot
            reading.follow(place: spot.place)
            engine.goTo(place: spot.place)
            follows = Follow(device: spot.device ?? "", back: back)
        }
    }

    private func leave() {
        reading.pause()
        let task = UIApplication.shared.beginBackgroundTask()
        Task {
            try? await model.catalog.sync()
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    private func notice(_ follow: Follow) -> some View {
        HStack(spacing: 16) {
            Text("Continued from \(follow.device)")
            if let back = follow.back {
                Button("Go back") {
                    reading.choose(place: back)
                    engine.goTo(place: back)
                    follows = nil
                }
                .fontWeight(.semibold)
            }
        }
        .font(.subheadline)
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
        .background(.regularMaterial, in: .capsule)
        .padding()
        .transition(.opacity)
        .task(id: follow.id) {
            try? await Task.sleep(for: .seconds(8))
            follows = nil
        }
    }

    private func test() {
        testing = true
        reading.pause()
        clock.start()
        PageTurnTest(engine: engine, meter: clock.meter).start { result in
            clock.stop()
            testing = false
            reading.resume()
            report = result
            showsReport = true
        }
    }
}

private struct Follow: Identifiable {
    let id = UUID()
    let device: String
    let back: Place?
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
