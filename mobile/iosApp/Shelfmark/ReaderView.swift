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
    @StateObject private var flip = Flip()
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
    @State private var above: CGFloat = 0
    @State private var below: CGFloat = 0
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

    init(model: Model, book: Book, at: Quote?, engine: Pages) {
        self.model = model
        self.book = book
        self.engine = engine
        let spot = model.spots[KotlinLong(value: book.id)]
        _chosen = State(initialValue: model.reader.look)
        _guides = State(initialValue: model.library.shelf.needsGuide)
        let reading = model.catalog.reading(id: book.id)
        if let sheets = engine.sheets { reading.count(sheets: Int32(sheets.count)) }
        if let at {
            reading.visit(place: at.place)
            if let sheets = engine.sheets, let place = sheets.place { reading.reached(next: place) }
        }
        _reading = State(initialValue: reading)
        _back = State(initialValue: reading.back)
        _known = State(initialValue: spot)
        _continued = State(initialValue: at == nil ? spot : nil)
    }

    private var look: Look { chosen.shown(dark: scheme == .dark, minute: minute) }

    private var colors: ColorScheme? {
        switch chosen.paper {
        case .phone: chosen.night == nil ? nil : look.paper.isDark ? .dark : .light
        case .dark, .black: .dark
        default: .light
        }
    }

    var body: some View {
        turning
            .onReceive(model.$marks) { marks = $0[KotlinLong(value: book.id)] ?? [] }
            .task(id: marks) { await engine.draw(marks) }
            .task(id: engine.place) {
                end = await engine.pageEnd()
                guard let end, !reading.isVisit else { return }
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
        controls || showsContents || showsLook || guides || phase != .active || engine.selected != nil || engine.showsNote
            || editing != nil || sharing != nil || word != nil || translation != nil
    }

    private var voiced: some View {
        screen
            .onAppear {
                if let voice = engine.aloud { voices.follow(voice, of: book, in: model, reading, onRest: leave) }
            }
            .onChange(of: controls) { _, controls in if !controls { flip.close() } }
            .onChange(of: flip.isOpen) { sliding = nil }
            .onChange(of: flip.at) { if !skims { sliding = nil } }
            .onReceive(model.$reader) { chosen = $0.look }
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
                engine.onPull = {
                    controls = true
                    flip.open(engine.leaves())
                }
                engine.onJump = { jump { _ in } }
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
            .onChange(of: look) { _, look in
                flip.close()
                engine.apply(look: look)
            }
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
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { _ in flip.close() }
            .overlay { footer }
            .overlay { if flip.isOpen { previews } }
            .overlay(alignment: .top) {
                if controls { top.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { above = $0 } }
            }
            .overlay(alignment: .bottom) {
                VStack(spacing: 0) {
                    if let notice, !guides { banner(notice) }
                    if controls {
                        PagePreview(path: book.path, look: look, progress: skims && !flip.isOpen ? sliding : nil, sheets: engine.sheets)
                        bottom.onGeometryChange(for: CGFloat.self) { $0.size.height } action: { below = $0 }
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
            .animation(.easeOut(duration: 0.25), value: flip.isOpen)
            .statusBarHidden(!controls)
            .persistentSystemOverlays(controls ? .automatic : .hidden)
            .preferredColorScheme(colors)
    }

    private var previews: some View {
        FlipPreview(flip: flip, look: look, isRightToLeft: engine.isRightToLeft) { place in
            page(at: place.totalProgression).map { "Page \($0)" } ?? percent(place.totalProgression)
        } back: { place in
            backTo(place)
        } onOpen: { leaf in
            if leaf.id != flip.home?.id { jump { $0.goTo(place: leaf.place) } }
            controls = false
        } onBack: {
            controls = false
        }
        .padding(.top, above)
        .padding(.bottom, below)
        .background(Color(.secondarySystemBackground))
        .onTapGesture { flip.close() }
        .transition(.scale(scale: 1.4).combined(with: .opacity))
    }

    private var handle: some View {
        Button {
            if flip.isOpen { flip.close() } else { flip.open(engine.leaves()) }
        } label: {
            Capsule()
                .fill(.tertiary)
                .frame(width: 36, height: 5)
                .frame(maxWidth: .infinity)
                .frame(height: 28)
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel(flip.isOpen ? "Close the page previews" : "Look at other pages")
    }

    private var pull: some Gesture {
        DragGesture(minimumDistance: 16).onEnded { drag in
            guard abs(drag.translation.height) > max(32, abs(drag.translation.width)) else { return }
            if drag.translation.height < 0 { flip.open(engine.leaves()) } else { flip.close() }
        }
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
        if let selected = engine.selected {
            let quote = selected.quote
            SelectionBar(text: quote.text, entry: entry, word: $word, translation: $translation) { ink in
                mark(selected, ink)
            } onNote: {
                editing = MarkRef(id: mark(selected, nil))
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

    @discardableResult private func mark(_ selected: Selected, _ ink: Ink?) -> String {
        engine.clearSelection()
        return model.catalog.highlight(book: book.id, quote: selected.whole, over: selected.over, ink: ink)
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
        let shown = flip.isOpen ? flip.current?.place ?? engine.place : engine.place
        let progress = sliding ?? shown?.totalProgression ?? 0
        let outlook = reading.outlook(chapters: engine.chapters, at: progress)
        let starts: [Double] = engine.chapters.filter { $0.level == 0 }.compactMap { $0.start?.doubleValue }
        let dots = marks.compactMap { mark in
            mark.place.map { (place: $0.totalProgression, color: mark.ink.map { Color(argb: $0.color) } ?? .primary) }
        }
        return VStack(spacing: 4) {
            handle
            info(outlook.chapter?.title ?? "", outlook.chapterMinutes.map { "\(duration($0)) left in chapter" })
            PlaceSlider(place: progress, marks: Set(starts).subtracting([0]).sorted(), dots: dots) {
                sliding = $0
                skims = true
                if flip.isOpen { flip.look(at: $0) }
            } onEnd: { target in
                sliding = target
                skims = false
                if flip.isOpen { flip.look(at: target) } else { jump { $0.goTo(progress: target) } }
            }
            info(place(progress, outlook), outlook.bookMinutes.map { "\(duration($0)) left in book" })
            if let voice = engine.aloud { VoiceBar(model: model, voice: voice) }
            if paging != nil {
                Button("Stop automatic page turning", action: stopPaging)
                    .fontWeight(.semibold)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 8)
            }
            if let back, !flip.isOpen {
                Button(backTo(back)) { goBack(to: back) }
                    .fontWeight(.semibold)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.top, 8)
            }
        }
        .font(.footnote)
        .padding([.horizontal, .bottom])
        .background(.bar)
        .gesture(pull)
    }

    private func backTo(_ place: Place) -> String {
        "Back to \(page(at: place.totalProgression).map { "page \($0)" } ?? percent(place.totalProgression))"
    }

    @ViewBuilder private var footer: some View {
        if look.footer != .off, !engine.isFixed(), let place = engine.place {
            PageFooter(look: look, text: line(place.totalProgression))
        }
    }

    private func line(_ progress: Double) -> String {
        let outlook = reading.outlook(chapters: engine.chapters, at: progress)
        let text: String? = switch look.footer {
        case .page: outlook.page.map { "\($0) of \(outlook.pages ?? $0)" }
        case .chapter: outlook.chapterMinutes.map { "\(duration($0)) left in chapter" }
        default: outlook.bookMinutes.map { "\(duration($0)) left in book" }
        }
        return text ?? percent(progress)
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
            Form { LookSections(look: chosen, flows: engine.sheets == nil) { model.catalog.setLook(look: $0) } }
                .navigationTitle("Look")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .confirmationAction) { Button("Done") { showsLook = false } }
                }
        }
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
            let left = engine.place
            known = spot
            if reading.stays(newest: spot.place) {
                back = reading.back
                return
            }
            reading.follow(place: spot.place)
            engine.goTo(place: spot.place)
            tell(spot.device ?? "", back: left)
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

private struct PageFooter: View {
    let look: Look
    let text: String

    var body: some View {
        GeometryReader { space in
            Text(text)
                .font(.system(size: 12))
                .monospacedDigit()
                .foregroundStyle(Color(argb: look.paper.ink).opacity(0.6))
                .frame(maxWidth: .infinity)
                .frame(height: look.bottom(edge: space.safeAreaInsets.bottom))
                .background(look.scroll ? Color(argb: look.paper.background) : .clear)
                .frame(maxHeight: .infinity, alignment: .bottom)
                .ignoresSafeArea()
        }
        .ignoresSafeArea(.keyboard)
        .allowsHitTesting(false)
    }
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
