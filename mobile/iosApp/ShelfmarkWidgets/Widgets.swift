import SwiftUI
import WidgetKit

@main
struct ShelfmarkWidgets: WidgetBundle {
    var body: some Widget {
        BookWidget()
        TodayWidget()
    }
}

struct Moment: TimelineEntry {
    let date: Date
    let snapshot: Snapshot
    let day: Snapshot.Day
}

struct Timekeeper: TimelineProvider {
    func placeholder(in _: Context) -> Moment { moments(.example)[0] }

    func getSnapshot(in context: Context, completion: @escaping (Moment) -> Void) {
        let saved = Snapshot.load()
        completion(moments(context.isPreview && saved?.book == nil ? .example : saved ?? .empty)[0])
    }

    func getTimeline(in _: Context, completion: @escaping (Timeline<Moment>) -> Void) {
        completion(Timeline(entries: moments(Snapshot.load() ?? .empty), policy: .never))
    }

    private func moments(_ snapshot: Snapshot) -> [Moment] {
        let now = Date.now
        let current = snapshot.days.lastIndex { $0.start <= now } ?? 0
        return snapshot.days[current...].map { Moment(date: max(now, $0.start), snapshot: snapshot, day: $0) }
    }
}

struct BookWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "book", provider: Timekeeper()) { BookFace(moment: $0) }
            .configurationDisplayName("Current book")
            .description("The book you are in the middle of. The wide one also has your reading time today and your streak.")
            .supportedFamilies([.systemSmall, .systemMedium])
    }
}

struct TodayWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "today", provider: Timekeeper()) { TodayFace(moment: $0) }
            .configurationDisplayName("Reading today")
            .description("Your reading time today and your streak.")
            .supportedFamilies([.systemSmall, .accessoryCircular, .accessoryRectangular, .accessoryInline])
    }
}

private struct BookFace: View {
    let moment: Moment
    @Environment(\.widgetFamily) private var family
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let colors = moment.snapshot.colors(scheme)
        Group {
            if !moment.snapshot.hasAccount {
                Hint(text: "Open Shelfmark to sign in.")
            } else if let book = moment.snapshot.book {
                if family == .systemSmall { small(book, colors) } else { wide(book, colors) }
            } else {
                Hint(text: "Start a book or audiobook to see it here.")
            }
        }
        .foregroundStyle(Color(argb: colors.ink))
        .containerBackground(Color(argb: colors.surface), for: .widget)
        .widgetURL(moment.snapshot.book?.link)
    }

    private func small(_ book: Snapshot.Book, _ colors: Snapshot.Colors) -> some View {
        VStack(alignment: .leading, spacing: 0) {
            Jacket(book: book).frame(maxHeight: .infinity, alignment: .topLeading)
            Text(book.title).font(.footnote.weight(.semibold)).lineLimit(1).padding(.top, 8)
            Track(part: book.fraction, colors: colors).padding(.vertical, 5)
            Text(book.text).font(.caption2).foregroundStyle(Color(argb: colors.muted)).lineLimit(1)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func wide(_ book: Snapshot.Book, _ colors: Snapshot.Colors) -> some View {
        HStack(spacing: 14) {
            Jacket(book: book)
            VStack(alignment: .leading, spacing: 0) {
                Text(book.title).font(.subheadline.weight(.semibold)).lineLimit(2)
                Text(book.byline).font(.caption).foregroundStyle(Color(argb: colors.muted)).lineLimit(1)
                Spacer(minLength: 4)
                Track(part: book.fraction, colors: colors).padding(.bottom, 4)
                Text(book.detail).font(.caption2).foregroundStyle(Color(argb: colors.muted)).lineLimit(1)
                Link(destination: Snapshot.insights) {
                    HStack(spacing: 8) {
                        if moment.day.aim != nil { Ring(part: moment.day.part, width: 4, colors: colors).frame(width: 20, height: 20) }
                        Text(["\(moment.day.time) today", moment.day.row].compactMap { $0 }.joined(separator: " · "))
                            .font(.caption.weight(.semibold))
                            .lineLimit(1)
                            .minimumScaleFactor(0.8)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .padding(.top, 10)
            }
        }
    }
}

private struct TodayFace: View {
    let moment: Moment
    @Environment(\.widgetFamily) private var family
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let day = moment.day
        let colors = moment.snapshot.colors(scheme)
        Group {
            switch family {
            case .accessoryCircular:
                Gauge(value: day.part) {
                    Image(systemName: "book")
                } currentValueLabel: {
                    Text(day.time.replacingOccurrences(of: " min", with: "m").replacingOccurrences(of: " ", with: ""))
                }
                .gaugeStyle(.accessoryCircularCapacity)
                .accessibilityLabel("\(day.time) today")
            case .accessoryRectangular:
                VStack(alignment: .leading) {
                    Label("\(day.time) today", systemImage: "book").font(.headline).widgetAccentable()
                    if day.aim != nil { Gauge(value: day.part) {}.gaugeStyle(.accessoryLinearCapacity) }
                    if let row = day.row { Text(row) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            case .accessoryInline:
                Label(["\(day.time) today", day.row].compactMap { $0 }.joined(separator: " · "), systemImage: "book")
            default:
                if moment.snapshot.hasAccount { small(day, colors) } else { Hint(text: "Open Shelfmark to sign in.") }
            }
        }
        .foregroundStyle(family == .systemSmall ? Color(argb: colors.ink) : .primary)
        .containerBackground(Color(argb: colors.surface), for: .widget)
        .widgetURL(Snapshot.insights)
    }

    private func small(_ day: Snapshot.Day, _ colors: Snapshot.Colors) -> some View {
        VStack(alignment: .leading, spacing: 1) {
            HStack(alignment: .top) {
                Text("Today").font(.footnote).foregroundStyle(Color(argb: colors.muted))
                Spacer()
                if day.aim != nil { Ring(part: day.part, width: 6, colors: colors).frame(width: 40, height: 40) }
            }
            Spacer()
            Text(day.time).font(.title2.weight(.semibold)).lineLimit(1).minimumScaleFactor(0.7)
            if let aim = day.aim { Text(aim).font(.caption).foregroundStyle(Color(argb: colors.muted)) }
            if let row = day.row {
                Text(row).font(.caption.weight(.semibold)).foregroundStyle(Color(argb: colors.accent)).widgetAccentable().padding(.top, 3)
            }
        }
    }
}

private struct Hint: View {
    let text: String

    var body: some View {
        Text(text).font(.footnote).multilineTextAlignment(.center).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

private struct Jacket: View {
    let book: Snapshot.Book

    var body: some View {
        Color(argb: book.paint)
            .overlay {
                if let image = book.cover.flatMap(UIImage.init(data:)) {
                    Image(uiImage: image).resizable().widgetAccentedRenderingMode(.fullColor)
                }
            }
            .aspectRatio(2 / 3, contentMode: .fit)
            .clipShape(.rect(cornerRadius: 6))
            .accessibilityHidden(true)
    }
}

private struct Track: View {
    let part: Double
    let colors: Snapshot.Colors

    var body: some View {
        Capsule()
            .fill(Color(argb: colors.line))
            .overlay(alignment: .leading) {
                GeometryReader { space in
                    Capsule().fill(Color(argb: colors.accent)).frame(width: max(4, space.size.width * min(max(part, 0), 1))).widgetAccentable()
                }
            }
            .frame(height: 4)
            .accessibilityHidden(true)
    }
}

private struct Ring: View {
    let part: Double
    let width: CGFloat
    let colors: Snapshot.Colors

    var body: some View {
        ZStack {
            Circle().stroke(Color(argb: colors.line), lineWidth: width)
            if part > 0 {
                Circle()
                    .trim(from: 0, to: part)
                    .stroke(Color(argb: colors.accent), style: StrokeStyle(lineWidth: width, lineCap: .round))
                    .rotationEffect(.degrees(-90))
                    .widgetAccentable()
            }
            if part >= 1 {
                Image(systemName: "checkmark")
                    .font(.system(size: width * 2.2, weight: .bold))
                    .foregroundStyle(Color(argb: colors.accent))
            }
        }
        .padding(width / 2)
        .accessibilityHidden(true)
    }
}

private extension Color {
    init(argb: Int64) {
        self.init(
            red: Double((argb >> 16) & 0xFF) / 255,
            green: Double((argb >> 8) & 0xFF) / 255,
            blue: Double(argb & 0xFF) / 255
        )
    }
}

private extension Snapshot {
    static let example = Snapshot(
        hasAccount: true,
        book: Book(
            id: 0,
            title: "Alice's Adventures in Wonderland",
            byline: "Lewis Carroll",
            text: "42%",
            detail: "42% · About 1 h 35 min left",
            fraction: 0.42,
            listens: false,
            paint: 0xFF0D4F4A,
            cover: nil
        ),
        days: [Day(start: .distantPast, time: "25 min", aim: "of 30 min", part: 0.83, row: "12 days in a row")],
        light: .light,
        dark: .dark
    )
    static let empty = Snapshot(
        hasAccount: false,
        book: nil,
        days: [Day(start: .distantPast, time: "0 min", aim: nil, part: 0, row: nil)],
        light: .light,
        dark: .dark
    )

    func colors(_ scheme: ColorScheme) -> Colors { scheme == .dark ? dark : light }
}

private extension Snapshot.Colors {
    static let light = Self(surface: 0xFFFCFEFD, ink: 0xFF111E18, muted: 0xFF56645E, line: 0xFFD9E2DE, accent: 0xFF0D5E42)
    static let dark = Self(surface: 0xFF111916, ink: 0xFFEBF2EF, muted: 0xFF9FADA6, line: 0xFF29332E, accent: 0xFF71D6A3)
}
