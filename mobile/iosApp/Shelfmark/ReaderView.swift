import Combine
import Shared
import SwiftUI
import Translation

struct ReaderView<Pages: ReaderPages>: View {
    let model: Model
    let book: Book
    @ObservedObject var engine: Pages
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var phase
    @Environment(\.colorScheme) private var scheme
    @Environment(\.theme) private var theme
    @StateObject private var finder = Finder()
    @StateObject private var voices = VoiceControls()
    @State private var speech = Speech.off
    @State private var chosen: Look
    @State private var minute = Int32.minuteOfDay
    @State private var reading: Reading
    @State private var known: Spot?
    @State private var notice: Notice?
    @State private var continued: Spot?
    @State private var back: Place?
    @State private var reminder: Reminder?
    @State private var sliding: Double?
    @State private var skims = false
    @State private var controls = false
    @State private var showsContents = false
    @State private var showsLook = false
    @State private var guides: Bool
    @State private var entry: Entry?
    @State private var marks: [Marking] = []
    @State private var end: Place?
    @State private var finished = false
    @State private var paging: Int?
    @State private var editing: MarkRef?
    @State private var sharing: Sharing?
    @State private var word: Word?
    @State private var translation: String?

    init(model: Model, book: Book, engine: Pages) {
        self.model = model
        self.book = book
        self.engine = engine
        let spot = model.spots[KotlinLong(value: book.id)]
        _chosen = State(initialValue: model.library.shelf.look())
        _guides = State(initialValue: model.library.shelf.needsGuide)
        let reading = model.catalog.reading(id: book.id)
        if let sheets = engine.sheets { reading.count(sheets: Int32(sheets.count)) }
        _reading = State(initialValue: reading)
        _known = State(initialValue: spot)
        _continued = State(initialValue: spot)
    }

    private var look: Look { chosen.shown(dark: scheme == .dark, minute: minute) }

    private var colors: ColorScheme? {
        switch chosen.paper {
        case .phone: chosen.night == nil ? nil : look.paper == .dark ? .dark : .light
        case .dark: .dark
        default: .light
        }
    }

    var body: some View {
        turning
            .onReceive(model.$marks) { marks = $0[KotlinLong(value: book.id)] ?? [] }
            .task(id: marks) { await engine.draw(marks) }
            .task(id: engine.place) {
                end = await engine.pageEnd()
                guard let end else { return }
                if end.progression > 0.9999 && engine.isInLastSection()
                    || reading.isOver(chapters: engine.chapters, end: end.totalProgression) { finish() }
            }
            .task { for await found in model.catalog.entry(id: book.id) { entry = found } }
            .onChange(of: engine.selected == nil) { _, isGone in if !isGone { controls = false } }
            .sheet(item: $editing) { editing in
                if let mark = marks.first(where: { $0.id == editing.id }) {
                    MarkView(model: model, entry: entry, mark: mark)
                }
            }
            .sheet(item: $sharing) { sharing in
                if let entry { ShareView(model: model, text: sharing.id, entry: entry) }
            }
            .sheet(item: $word) { DictionaryPage(word: $0.id).ignoresSafeArea() }
            .translationPresentation(
                isPresented: Binding { translation != nil } set: { if !$0 { translation = nil } },
                text: translation ?? ""
            )
            .tint(Color(argb: ((colors ?? scheme) == .dark ? theme.dark : theme.light).accent))
    }

    private var turning: some View {
        voiced
            .task(id: Turning(pause: waits ? nil : paging, place: engine.place)) {
                guard let paging, !waits else { return }
                while true {
                    try? await Task.sleep(for: .seconds(paging))
                    if Task.isCancelled { return }
                    engine.turn(forward: true)
                }
            }
            .task(id: speech == .playing ? nil : engine.place) {
                UIApplication.shared.isIdleTimerDisabled = true
                try? await Task.sleep(for: .seconds(300))
                if !Task.isCancelled { UIApplication.shared.isIdleTimerDisabled = false }
            }
            .onDisappear { UIApplication.shared.isIdleTimerDisabled = false }
    }

    private var waits: Bool {
        controls || showsContents || showsLook || guides || phase != .active || engine.selected != nil
            || editing != nil || sharing != nil || word != nil || translation != nil
    }

    private var voiced: some View {
        screen
            .onAppear {
                if let voice = engine.aloud { voices.follow(voice, of: book, in: model, reading, onRest: leave) }
            }
            .onReceive(speaking) { next in
                speech = next
                if next == .playing, paging != nil { stopPaging() }
            }
            .onReceive(failing) { _ in
                notice = Notice(text: "Your phone can't read this book aloud. Check the voices in the phone's settings under Accessibility.")
            }
    }

    private var screen: some View {
        pages
            .onAppear {
                engine.onMiddleTap = {
                    engine.clearFound()
                    controls.toggle()
                }
                engine.onMark = { editing = MarkRef(id: $0) }
            }
            .onAppear {
                if let continued, let device = continued.device { tell(device, back: continued.back) }
                continued = nil
            }
            .onDisappear {
                voices.close()
                leave()
            }
            .onChange(of: phase, initial: true) { _, phase in
                if phase == .active { enter() }
                if phase == .background { leave() }
            }
            .onChange(of: engine.place) { _, place in
                if let place { reading.reached(next: place) }
                back = reading.back
                sliding = nil
            }
            .onChange(of: look) { _, look in engine.apply(look: look) }
            .task(id: reminder) { await remind() }
            .task {
                while !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(30))
                    minute = .minuteOfDay
                }
            }
            .sheet(isPresented: $showsContents) { contents }
            .sheet(isPresented: $showsLook) { lookSettings.presentationDetents([.medium, .large]) }
    }

    private var speaking: AnyPublisher<Speech, Never> {
        engine.aloud?.$speech.eraseToAnyPublisher() ?? Empty().eraseToAnyPublisher()
    }

    private var failing: AnyPublisher<Void, Never> {
        engine.aloud?.failures.eraseToAnyPublisher() ?? Empty().eraseToAnyPublisher()
    }

    private var pages: some View {
        Page(controller: engine.controller)
            .ignoresSafeArea()
            .background(Color(argb: look.paper.background).ignoresSafeArea())
            .overlay(alignment: .top) { if controls { top } }
            .overlay(alignment: .bottom) {
                VStack(spacing: 0) {
                    if let notice, !guides { banner(notice) }
                    if controls {
                        PagePreview(path: book.path, look: look, progress: skims ? sliding : nil, sheets: engine.sheets)
                        bottom
                    }
                }
            }
            .overlay(alignment: engine.selected?.isLow == true ? .top : .bottom) { selection }
            .overlay {
                if guides {
                    TapGuide(look: look, isRightToLeft: engine.isRightToLeft) {
                        guides = false
                        model.library.shelf.guided()
                    }
                }
            }
            .animation(.easeOut(duration: 0.15), value: controls)
            .statusBarHidden(!controls)
            .persistentSystemOverlays(controls ? .automatic : .hidden)
            .preferredColorScheme(colors)
    }

    private var top: some View {
        HStack(spacing: 20) {
            Button("Back to books", systemImage: "chevron.left") { dismiss() }
            Text(book.title)
                .font(.headline)
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
            bookmark
            timer
            Button("Look", systemImage: "textformat.size") { showsLook = true }
            Button("Contents", systemImage: "list.bullet") { showsContents = true }
        }
        .labelStyle(.iconOnly)
        .padding()
        .background(.bar)
    }

    @ViewBuilder private var selection: some View {
        if let quote = engine.selected?.quote {
            SelectionBar(text: quote.text, entry: entry, word: $word, translation: $translation) { ink in
                mark(quote, ink)
            } onNote: {
                editing = MarkRef(id: mark(quote, model.catalog.ink))
            } onShare: {
                engine.clearSelection()
                sharing = Sharing(id: quote.text)
            } onLookUp: {
                model.catalog.lookedUp(book: book.id, quote: quote)
            } onCopy: {
                engine.clearSelection()
            }
            .padding()
        }
    }

    @discardableResult private func mark(_ quote: Quote, _ ink: Ink) -> String {
        engine.clearSelection()
        return model.catalog.mark(book: book.id, quote: quote, ink: ink)
    }

    private var bookmark: some View {
        let found = engine.place.flatMap { MarkingKt.bookmark(marks, place: $0, end: end?.progression ?? 0) }
        return Button(found == nil ? "Bookmark" : "Remove bookmark", systemImage: found == nil ? "bookmark" : "bookmark.fill") {
            if let found {
                model.catalog.remove(mark: found)
            } else if let place = engine.place {
                let chapter = reading.outlook(chapters: engine.chapters, at: place.totalProgression).chapter?.title
                let quote = Quote(place: place, before: "", text: "", after: "", chapter: chapter)
                _ = model.catalog.mark(book: book.id, quote: quote, ink: nil)
            }
        }
    }

    private var timer: some View {
        Menu {
            Group {
                Section("Remind me after") {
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
                Picker("Turn pages automatically", selection: pause) {
                    Text("Off").tag(Int?.none)
                    ForEach([15, 30, 45, 60, 90, 120], id: \.self) { Text("After \(length($0))").tag(Int?.some($0)) }
                }
                .pickerStyle(.menu)
            }
            .labelStyle(.titleAndIcon)
        } label: {
            Label("Reading timer", systemImage: reminder == nil && paging == nil ? "timer" : "timer.circle.fill")
        }
    }

    private var pause: Binding<Int?> {
        Binding(get: { paging }, set: { seconds in
            guard let seconds else { return stopPaging() }
            paging = seconds
            engine.aloud?.stop()
            controls = false
            notice = Notice(text: "Pages turn by themselves after \(length(seconds)).", action: "Stop", act: stopPaging)
        })
    }

    private func stopPaging() {
        paging = nil
        notice = nil
    }

    private func length(_ seconds: Int) -> String {
        seconds < 60 ? "\(seconds) s" : "\((Double(seconds) / 60).formatted()) min"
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
        let dots = marks.compactMap { mark in
            mark.place.map { (place: $0.totalProgression, color: mark.ink.map { Color(argb: $0.color) } ?? .primary) }
        }
        return VStack(spacing: 4) {
            info(outlook.chapter?.title ?? "", outlook.chapterMinutes.map { "\(duration($0)) left in chapter" })
            PlaceSlider(place: progress, marks: Set(starts).subtracting([0]).sorted(), dots: dots) {
                sliding = $0
                skims = true
            } onEnd: { target in
                sliding = target
                skims = false
                jump { $0.goTo(progress: target) }
            }
            info(place(progress, outlook), outlook.bookMinutes.map { "\(duration($0)) left in book" })
            if let voice = engine.aloud { VoiceBar(model: model, voice: voice) }
            if paging != nil {
                Button("Stop automatic page turning", action: stopPaging)
                    .fontWeight(.semibold)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 8)
            }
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
            reading: reading,
            marks: MarksView(model: model, entry: entry, marks: marks, page: page) { mark in
                if let place = mark.place { leaveContents { $0.goTo(place: place) } }
            },
            onJump: leaveContents
        )
    }

    private func leaveContents(_ go: (Pages) -> Void) {
        jump(go)
        showsContents = false
        controls = false
    }

    private var lookSettings: some View {
        NavigationStack {
            settings
                .navigationTitle("Look")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) { Button("Done") { showsLook = false } }
                }
        }
    }

    private func choice<Value: Hashable>(
        _ title: String,
        _ value: Binding<Value>,
        @ViewBuilder options: () -> some View
    ) -> some View {
        LabeledContent(title) {
            Picker(title, selection: value, content: options)
                .pickerStyle(.segmented)
                .labelsHidden()
                .fixedSize()
        }
    }

    private func time(_ title: String, _ minute: Int32, night: @escaping (Int32) -> Night) -> some View {
        let start = Calendar.current.startOfDay(for: .now)
        let date = Calendar.current.date(bySettingHour: Int(minute) / 60, minute: Int(minute) % 60, second: 0, of: start) ?? start
        let shown = Binding { date } set: { change(chosen.with(night: night($0.minuteOfDay))) }
        return DatePicker(title, selection: shown, displayedComponents: .hourAndMinute)
    }

    private var settings: some View {
        Form {
            if engine.sheets == nil {
                Stepper {
                    LabeledContent("Text size", value: chosen.size, format: .percent.precision(.fractionLength(0)))
                } onIncrement: {
                    change(chosen.larger())
                } onDecrement: {
                    change(chosen.smaller())
                }
            }
            choice("Paper", binding(\.paper) { $0.with(paper: $1) }) {
                Text("Auto").tag(Paper.phone)
                Text("Light").tag(Paper.light)
                Text("Sepia").tag(Paper.sepia)
                Text("Dark").tag(Paper.dark)
            }
            if chosen.paper == .phone {
                choice("Dark pages", binding(\.nightly) { $0.with(night: $1 ? Night(from: 22 * 60, to: 7 * 60) : nil) }) {
                    Text("As phone").tag(false)
                    Text("Set times").tag(true)
                }
                if let night = chosen.night {
                    time("From", night.from) { Night(from: $0, to: night.to) }
                    time("To", night.to) { Night(from: night.from, to: $0) }
                }
            }
            if engine.sheets == nil {
                choice("Font", binding(\.font) { $0.with(font: $1) }) {
                    Text("Book").tag(Typeface.book)
                    Text("Serif").tag(Typeface.serif)
                    Text("Sans").tag(Typeface.sans)
                }
                choice("Line spacing", binding(\.lines) { $0.with(lines: $1) }) {
                    ForEach(Lines.allCases, id: \.self) { Text($0.height?.stringValue ?? "Book").tag($0) }
                }
                choice("Margins", binding(\.margins) { $0.with(margins: $1) }) {
                    Text("Narrow").tag(Margins.narrow)
                    Text("Medium").tag(Margins.medium)
                    Text("Wide").tag(Margins.wide)
                }
                choice("Alignment", binding(\.align) { $0.with(align: $1) }) {
                    Text("Book").tag(Align.book)
                    Text("Left").tag(Align.left)
                    Text("Justified").tag(Align.justify)
                }
            }
            Toggle("Slide pages", isOn: binding(\.slide) { $0.with(slide: $1) })
            Toggle("Next page on both edges", isOn: binding(\.edgesForward) { $0.with(edgesForward: $1) })
        }
    }

    private func binding<Value>(_ value: KeyPath<Look, Value>, set: @escaping (Look, Value) -> Look) -> Binding<Value> {
        Binding(get: { chosen[keyPath: value] }, set: { change(set(chosen, $0)) })
    }

    private func change(_ next: Look) {
        model.library.shelf.saveLook(look: next)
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

    private func finish() {
        paging = nil
        guard !finished, let entry, entry.state != .read else { return }
        finished = true
        notice = Notice(text: "You have finished this book.", action: "Mark as read") {
            model.catalog.setStatus(entry: entry, status: .read)
        }
    }

    private func remind() async {
        guard let set = reminder else { return }
        while !reading.isTimeUp() {
            try? await Task.sleep(for: .seconds(1))
            if Task.isCancelled { return }
        }
        reading.forgetReminder()
        reminder = nil
        paging = nil
        if speech == .playing { engine.aloud?.pause() }
        notice = Notice(text: set.minutes.map { "You have read for \($0) minutes." } ?? "The chapter is over.")
    }

    private func enter() {
        reading.resume()
        Task {
            guard let spot = try? await model.catalog.newer(id: book.id, known: known) else { return }
            let back = engine.place
            known = spot
            reading.follow(place: spot.place)
            engine.goTo(place: spot.place)
            tell(spot.device ?? "", back: back)
        }
    }

    private func tell(_ device: String, back: Place?) {
        notice = Notice(text: "Continued from \(device)", action: "Go back", act: back.map { back in { goBack(to: back) } })
    }

    private func leave() {
        if engine.aloud?.speech != .playing { reading.pause() }
        let task = UIApplication.shared.beginBackgroundTask()
        Task {
            try? await model.catalog.sync()
            UIApplication.shared.endBackgroundTask(task)
        }
    }

    private func banner(_ shown: Notice) -> some View {
        HStack(spacing: 16) {
            Text(shown.text)
            if let act = shown.act {
                Button(shown.action) {
                    act()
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
}

private struct Notice: Identifiable {
    let id = UUID()
    let text: String
    var action = ""
    var act: (() -> Void)?
}

private struct Turning: Equatable {
    let pause: Int?
    let place: Place?
}

private struct Page: UIViewControllerRepresentable {
    let controller: UIViewController

    func makeUIViewController(context _: Context) -> UIViewController { controller }

    func updateUIViewController(_: UIViewController, context _: Context) {}
}

private struct TapGuide: View {
    let look: Look
    let isRightToLeft: Bool
    let onDone: () -> Void

    var body: some View {
        let ink = Color(argb: look.paper.ink)
        VStack(spacing: 0) {
            GeometryReader { space in
                HStack(spacing: 0) {
                    zone(isRightToLeft ? "Next page" : "Previous page").frame(width: space.size.width * 0.3).background(ink.opacity(0.08))
                    zone("Menu")
                    zone(isRightToLeft ? "Previous page" : "Next page").frame(width: space.size.width * 0.3).background(ink.opacity(0.08))
                }
                .environment(\.layoutDirection, .leftToRight)
                .foregroundStyle(ink)
            }
            .ignoresSafeArea(edges: .top)
            VStack(spacing: 16) {
                Text("Tap a side to turn the page, or swipe. Tap the middle for the menu.").foregroundStyle(ink)
                Button("Got it", action: onDone).buttonStyle(.borderedProminent)
            }
            .padding(24)
        }
        .multilineTextAlignment(.center)
        .background(Color(argb: look.paper.background).opacity(0.95), ignoresSafeAreaEdges: .all)
        .contentShape(.rect)
        .onTapGesture(perform: onDone)
    }

    private func zone(_ label: String) -> some View {
        Text(label)
            .font(.headline)
            .padding(8)
            .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

extension Int32 {
    static var minuteOfDay: Int32 { Date.now.minuteOfDay }
}

extension Date {
    var minuteOfDay: Int32 {
        let time = Calendar.current.dateComponents([.hour, .minute], from: self)
        return Int32((time.hour ?? 0) * 60 + (time.minute ?? 0))
    }
}

private extension Look {
    var nightly: Bool { night != nil }

    func with(
        paper: Paper? = nil,
        font: Typeface? = nil,
        lines: Lines? = nil,
        margins: Margins? = nil,
        align: Align? = nil,
        slide: Bool? = nil,
        edgesForward: Bool? = nil
    ) -> Look {
        doCopy(
            size: size,
            paper: paper ?? self.paper,
            night: night,
            font: font ?? self.font,
            lines: lines ?? self.lines,
            margins: margins ?? self.margins,
            align: align ?? self.align,
            slide: slide ?? self.slide,
            edgesForward: edgesForward ?? self.edgesForward
        )
    }

    func with(night: Night?) -> Look {
        doCopy(
            size: size,
            paper: paper,
            night: night,
            font: font,
            lines: lines,
            margins: margins,
            align: align,
            slide: slide,
            edgesForward: edgesForward
        )
    }
}
