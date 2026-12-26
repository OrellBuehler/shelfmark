import Shared
import ShelfmarkReader
import SwiftUI

struct ReaderSettingsView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let look = model.reader.look
        SettingsList(title: "Reader") {
            Section {
                LookPreview(look: look.shown(dark: scheme == .dark, minute: .minuteOfDay))
                    .listRowInsets(EdgeInsets())
            }
            LookSections(look: look, flows: true, change: change)
            Section {
                Toggle(isOn: Binding(get: { model.reader.shared }, set: { model.catalog.shareLook(on: $0) })) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Use these settings on all my devices")
                        Small("Saved with your account. Turn it off to use other settings on this phone.")
                    }
                }
                if !model.reader.isStandard {
                    Button("Back to the defaults") { model.catalog.resetLook() }
                }
            }
        }
    }

    private func change(_ look: Look) {
        model.catalog.setLook(look: look)
    }
}

struct LookSections: View {
    let look: Look
    let flows: Bool
    let change: (Look) -> Void

    var body: some View {
        paper
        if flows {
            text
            spacing
        }
        Section("Turning pages") {
            if flows { Toggle("Scroll instead of turning pages", isOn: binding(\.scroll) { $0.with(scroll: $1) }) }
            Toggle("Slide pages", isOn: binding(\.slide) { $0.with(slide: $1) })
            Toggle("Next page on both edges", isOn: binding(\.edgesForward) { $0.with(edgesForward: $1) })
        }
        if flows {
            Section("At the bottom of the page") {
                Picker("At the bottom of the page", selection: binding(\.footer) { $0.with(footer: $1) }) {
                    Text("Nothing").tag(Footer.off)
                    Text("Page number").tag(Footer.page)
                    Text("Time left in the chapter").tag(Footer.chapter)
                    Text("Time left in the book").tag(Footer.book)
                }
                .pickerStyle(.inline)
                .labelsHidden()
            }
        }
    }

    private var paper: some View {
        Section("Paper") {
            HStack(spacing: 0) {
                ForEach(Paper.allCases, id: \.self) { paper in
                    PaperCard(paper: paper, chosen: paper == look.paper) { change(look.with(paper: paper)) }
                }
            }
            if look.paper == .phone {
                choice("Dark pages", binding(\.nightly) { $0.during(night: $1 ? Night(from: 22 * 60, to: 7 * 60) : nil) }) {
                    Text("As phone").tag(false)
                    Text("Set times").tag(true)
                }
                if let night = look.night {
                    time("From", night.from) { Night(from: $0, to: night.to) }
                    time("To", night.to) { Night(from: night.from, to: $0) }
                }
            }
        }
    }

    private var text: some View {
        Section("Text") {
            Stepper {
                LabeledContent("Text size", value: look.size, format: .percent.precision(.fractionLength(0)))
            } onIncrement: {
                change(look.larger())
            } onDecrement: {
                change(look.smaller())
            }
            choice("Font", binding(\.font) { $0.with(font: $1) }) {
                Text("Book").tag(Typeface.book)
                Text("Serif").tag(Typeface.serif)
                Text("Sans").tag(Typeface.sans)
            }
            choice("Alignment", binding(\.align) { $0.with(align: $1) }) {
                Text("Book").tag(Align.book)
                Text("Left").tag(Align.left)
                Text("Justified").tag(Align.justify)
            }
            Toggle("Hyphenation", isOn: binding(\.hyphenate) { $0.with(hyphenate: $1) })
        }
    }

    private var spacing: some View {
        Section("Spacing") {
            choice("Lines", binding(\.lines) { $0.with(lines: $1) }) {
                ForEach(Lines.allCases, id: \.self) { Text($0.height?.stringValue ?? "Book").tag($0) }
            }
            choice("Paragraphs", binding(\.paragraphs) { $0.with(paragraphs: $1) }) {
                Text("Book").tag(Paragraphs.book)
                Text("None").tag(Paragraphs.joined)
                Text("Small").tag(Paragraphs.small)
                Text("Large").tag(Paragraphs.large)
            }
            choice("Letters", binding(\.letters) { $0.with(letters: $1) }) { widths }
            choice("Words", binding(\.words) { $0.with(words: $1) }) { widths }
            choice("Margins", binding(\.margins) { $0.with(margins: $1) }) {
                Text("Narrow").tag(Margins.narrow)
                Text("Medium").tag(Margins.medium)
                Text("Wide").tag(Margins.wide)
            }
        }
    }

    @ViewBuilder private var widths: some View {
        Text("Normal").tag(Spacing.normal)
        Text("Wide").tag(Spacing.wide)
        Text("Wider").tag(Spacing.wider)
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
        let shown = Binding { date } set: { change(look.during(night: night($0.minuteOfDay))) }
        return DatePicker(title, selection: shown, displayedComponents: .hourAndMinute)
    }

    private func binding<Value>(_ value: KeyPath<Look, Value>, set: @escaping (Look, Value) -> Look) -> Binding<Value> {
        Binding(get: { look[keyPath: value] }, set: { change(set(look, $0)) })
    }
}

private struct PaperCard: View {
    let paper: Paper
    let chosen: Bool
    let onChoose: () -> Void

    var body: some View {
        let isAuto = paper == .phone
        let sides = [paper, isAuto ? .dark : paper].map { Color(argb: $0.background) }
        Button(action: onChoose) {
            VStack(spacing: 6) {
                HStack(spacing: 0) { ForEach(sides.indices, id: \.self) { sides[$0] } }
                    .frame(width: 44, height: 44)
                    .overlay {
                        if !isAuto { Text("Aa").foregroundStyle(Color(argb: paper.ink)).accessibilityHidden(true) }
                    }
                    .clipShape(.circle)
                    .overlay { Circle().strokeBorder(chosen ? AnyShapeStyle(.tint) : AnyShapeStyle(.separator), lineWidth: chosen ? 3 : 1) }
                Text(paper.label).font(.caption).lineLimit(1)
            }
            .frame(maxWidth: .infinity)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }
}

private struct LookPreview: View {
    let look: Look
    @Environment(\.displayScale) private var scale
    @State private var picture: UIImage?

    var body: some View {
        GeometryReader { space in
            Color(argb: look.paper.background)
                .overlay { if let picture { Image(uiImage: picture).resizable() } }
                .task(id: Drawing(look: look, size: space.size)) { await draw(space.size) }
        }
        .frame(height: 200)
        .accessibilityHidden(true)
    }

    private func draw(_ size: CGSize) async {
        guard size.width > 0, let path = Bundle.main.path(forResource: "preview", ofType: "epub") else { return }
        let style = look.with(footer: .off).style(edges: .zero, scroll: false)
        let screen = Screen(width: UInt32(size.width * scale), height: UInt32(size.height * scale), density: Float(scale))
        let drawn = await Task.detached {
            (try? EpubReader.open(path: path, screen: screen, style: style))?.picture(at: 0, width: Int(screen.width))
        }.value
        if !Task.isCancelled { picture = drawn }
    }
}

private struct Drawing: Equatable {
    let look: Look
    let size: CGSize
}

private extension Paper {
    var label: String {
        switch self {
        case .phone: "Auto"
        case .light: "Light"
        case .sepia: "Sepia"
        case .dark: "Dark"
        case .black: "Black"
        }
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
        edgesForward: Bool? = nil,
        scroll: Bool? = nil,
        hyphenate: Bool? = nil,
        footer: Footer? = nil,
        paragraphs: Paragraphs? = nil,
        letters: Spacing? = nil,
        words: Spacing? = nil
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
            edgesForward: edgesForward ?? self.edgesForward,
            scroll: scroll ?? self.scroll,
            hyphenate: hyphenate ?? self.hyphenate,
            footer: footer ?? self.footer,
            volumeKeys: volumeKeys,
            paragraphs: paragraphs ?? self.paragraphs,
            letters: letters ?? self.letters,
            words: words ?? self.words
        )
    }
}
