import Shared
import SwiftUI

struct ReaderView<Pages: ReaderPages>: View {
    let model: Model
    let book: Book
    let onReopen: () -> Void
    @ObservedObject var engine: Pages
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @Environment(\.colorScheme) private var scheme
    @StateObject private var clock = FrameClock()
    @StateObject private var finder = Finder()
    @State private var chosen: Look
    @State private var reading: Reading
    @State private var known: Spot?
    @State private var notice: Notice?
    @State private var back: Place?
    @State private var reminder: Reminder?
    @State private var sliding: Double?
    @State private var skims = false
    @State private var controls = false
    @State private var showsContents = false
    @State private var showsLook = false
    @State private var afterLook: (() -> Void)?
    @State private var testing = false
    @State private var showsReport = false
    @State private var report: PageTurnReport?

    init(model: Model, book: Book, engine: Pages, onReopen: @escaping () -> Void) {
        self.model = model
        self.book = book
        self.onReopen = onReopen
        self.engine = engine
        let spot = model.spots[KotlinLong(value: book.id)]
        _chosen = State(initialValue: model.library.shelf.look())
        _reading = State(initialValue: model.catalog.reading(id: book.id))
        _known = State(initialValue: spot)
        _notice = State(initialValue: spot?.device.map { Notice(text: "Continued from \($0)", back: spot?.back) })
    }

    private var look: Look { chosen.shown(dark: scheme == .dark) }

    private var colors: ColorScheme? {
        switch chosen.paper {
        case .phone: nil
        case .dark: .dark
        default: .light
        }
    }

    var body: some View {
        Page(controller: engine.controller)
            .ignoresSafeArea()
            .background(Color(argb: look.paper.background).ignoresSafeArea())
            .overlay(alignment: .top) { if controls, !testing { top } }
            .overlay(alignment: .bottom) {
                VStack(spacing: 0) {
                    if let notice { banner(notice) }
                    if controls, !testing {
                        PagePreview(path: book.path, look: look, progress: skims ? sliding : nil)
                        bottom
                    }
                }
            }
            .animation(.easeOut(duration: 0.15), value: controls)
            .statusBarHidden(!controls)
            .persistentSystemOverlays(controls ? .automatic : .hidden)
            .preferredColorScheme(colors)
            .onAppear {
                engine.onMiddleTap = {
                    engine.clearFound()
                    controls.toggle()
                }
            }
            .onDisappear(perform: leave)
            .onChange(of: phase, initial: true) { _, phase in
                if phase == .active { enter() }
                if phase == .background { leave() }
            }
            .onChange(of: engine.place) { _, place in
                if let place, !testing { reading.reached(next: place) }
                back = reading.back
                sliding = nil
            }
            .onChange(of: look) { _, look in engine.apply(look: look) }
            .task(id: reminder) { await remind() }
            .sheet(isPresented: $showsContents) { contents }
            .sheet(isPresented: $showsLook, onDismiss: {
                afterLook?()
                afterLook = nil
            }) {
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
            timer
            Button("Look", systemImage: "textformat.size") { showsLook = true }
            Button("Contents", systemImage: "list.bullet") { showsContents = true }
        }
        .labelStyle(.iconOnly)
        .padding()
        .background(.bar)
    }

    private var timer: some View {
        Menu {
            Group {
                ForEach([15, 30, 45, 60], id: \.self) { (minutes: Int32) in
                    timerButton("\(minutes) min", chosen: reminder?.minutes?.int32Value == minutes) {
                        reading.remind(minutes: minutes)
                    }
                }
                timerButton("End of chapter", chosen: reminder != nil && reminder?.minutes == nil) {
                    reading.remindAfterChapter(chapters: engine.chapters)
                }
                if reminder != nil {
                    timerButton("Turn off", chosen: false) { reading.forgetReminder() }
                }
            }
            .labelStyle(.titleAndIcon)
        } label: {
            Label("Reading timer", systemImage: reminder == nil ? "timer" : "timer.circle.fill")
        }
    }

    private func timerButton(_ title: String, chosen: Bool, change: @escaping () -> Void) -> some View {
        Button {
            change()
            reminder = reading.reminder
        } label: {
            if chosen {
                Label(title, systemImage: "checkmark")
            } else {
                Text(title)
            }
        }
    }

    private var bottom: some View {
        let progress = sliding ?? engine.place?.totalProgression ?? 0
        let outlook = reading.outlook(chapters: engine.chapters, at: progress)
        let starts: [Double] = engine.chapters.filter { $0.level == 0 }.compactMap { $0.start?.doubleValue }
        return VStack(spacing: 4) {
            info(outlook.chapter?.title ?? "", outlook.chapterMinutes.map { "\(duration($0)) left in chapter" })
            PlaceSlider(place: progress, marks: Set(starts).subtracting([0]).sorted()) {
                sliding = $0
                skims = true
            } onEnd: { target in
                sliding = target
                skims = false
                jump { $0.goTo(progress: target) }
            }
            info(place(progress, outlook), outlook.bookMinutes.map { "\(duration($0)) left in book" })
            if let back {
                Button("Back to \(page(at: back.totalProgression).map { "page \($0)" } ?? percent(back.totalProgression))") { goBack(to: back) }
                    .fontWeight(.semibold)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 8)
            }
        }
        .font(.footnote)
        .padding()
        .background(.bar)
    }

    private func info(_ start: String, _ end: String?) -> some View {
        HStack(spacing: 16) {
            Text(start).lineLimit(1)
            Spacer(minLength: 0)
            if let end { Text(end).foregroundStyle(.secondary) }
        }
        .monospacedDigit()
    }

    private func place(_ progress: Double, _ outlook: Outlook) -> String {
        guard let page = outlook.page, let pages = outlook.pages else { return percent(progress) }
        return "Page \(page) of \(pages) · \(percent(progress))"
    }

    private func page(at progress: Double) -> Int? { reading.page(at: progress)?.intValue }

    private func percent(_ progress: Double) -> String {
        progress.formatted(.percent.precision(.fractionLength(0)))
    }

    private func duration(_ minutes: KotlinInt) -> String {
        Duration.seconds(minutes.intValue * 60).formatted(.units(allowed: [.hours, .minutes], width: .abbreviated))
    }

    private var contents: some View {
        ContentsView(
            engine: engine,
            current: reading.outlook(chapters: engine.chapters, at: engine.place?.totalProgression ?? 0).chapter,
            finder: finder,
            page: page
        ) { go in
            jump(go)
            showsContents = false
            controls = false
        }
    }

    private var lookSettings: some View {
        Form {
            Stepper {
                LabeledContent("Text size", value: chosen.size, format: .percent.precision(.fractionLength(0)))
            } onIncrement: {
                change(chosen.larger())
            } onDecrement: {
                change(chosen.smaller())
            }
            Picker("Paper", selection: binding(\.paper) { look, paper in look.with(paper: paper) }) {
                Text("Auto").tag(Paper.phone)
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
            Button("Test page turns") {
                afterLook = test
                showsLook = false
            }
        }
    }

    private func binding<Value>(_ value: KeyPath<Look, Value>, set: @escaping (Look, Value) -> Look) -> Binding<Value> {
        Binding(get: { chosen[keyPath: value] }, set: { change(set(chosen, $0)) })
    }

    private func change(_ next: Look) {
        model.library.shelf.saveLook(look: next)
        if next.engine != chosen.engine {
            afterLook = onReopen
            showsLook = false
        }
        chosen = next
    }

    private func jump(_ go: (Pages) -> Void) {
        reading.leave()
        back = reading.back
        go(engine)
    }

    private func goBack(to place: Place) {
        reading.choose(place: place)
        back = nil
        engine.goTo(place: place)
    }

    private func remind() async {
        guard let set = reminder else { return }
        while !reading.isTimeUp() {
            try? await Task.sleep(for: .seconds(1))
            if Task.isCancelled { return }
        }
        reading.forgetReminder()
        reminder = nil
        notice = Notice(text: set.minutes.map { "You have read for \($0) minutes." } ?? "The chapter is over.", back: nil)
    }

    private func enter() {
        reading.resume()
        Task {
            guard let spot = try? await model.catalog.newer(id: book.id, known: known) else { return }
            let back = engine.place
            known = spot
            reading.follow(place: spot.place)
            engine.goTo(place: spot.place)
            notice = Notice(text: "Continued from \(spot.device ?? "")", back: back)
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

    private func banner(_ shown: Notice) -> some View {
        HStack(spacing: 16) {
            Text(shown.text)
            if let back = shown.back {
                Button("Go back") {
                    goBack(to: back)
                    notice = nil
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
        .task(id: shown.id) {
            try? await Task.sleep(for: .seconds(8))
            if !Task.isCancelled { notice = nil }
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

private struct Notice: Identifiable {
    let id = UUID()
    let text: String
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
