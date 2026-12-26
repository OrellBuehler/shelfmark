import Shared
import SwiftUI

struct BarsView: View {
    let bars: [Bar]
    let height: CGFloat
    var pages = false
    var goal: Int64 = 0
    var chosen: Int64?
    let label: (Int, Bar) -> String
    var describe: ((Bar) -> String)?
    var onChoose: (Int64) -> Void = { _ in }
    @Environment(\.palette) private var palette

    var body: some View {
        let most = max(bars.map(amount).max() ?? 0, goal, 1)
        VStack(spacing: 4) {
            HStack(alignment: .bottom, spacing: 0) {
                ForEach(bars, id: \.first) { bar in
                    if let describe {
                        Button { onChoose(bar.first) } label: { column(bar, most) }
                            .buttonStyle(.plain)
                            .disabled(bar.isAhead)
                            .accessibilityLabel(describe(bar))
                            .accessibilityAddTraits(bar.first == chosen ? .isSelected : [])
                    } else {
                        column(bar, most)
                    }
                }
            }
            .frame(height: height)
            .overlay(alignment: .bottom) {
                if goal > 0 {
                    Dashes()
                        .stroke(Color(argb: palette.muted), style: StrokeStyle(lineWidth: 1, dash: [4, 4]))
                        .frame(height: 1)
                        .offset(y: -height * CGFloat(goal) / CGFloat(most))
                        .allowsHitTesting(false)
                }
            }
            Rectangle().fill(Color(argb: palette.line)).frame(height: 1)
            HStack(spacing: 0) {
                ForEach(bars.indices, id: \.self) { index in
                    Text(label(index, bars[index]))
                        .font(.caption2)
                        .foregroundStyle(Color(argb: palette.muted))
                        .fixedSize()
                        .frame(minWidth: 0, maxWidth: .infinity)
                }
            }
            .accessibilityHidden(true)
        }
    }

    private func amount(_ bar: Bar) -> Int64 {
        pages ? bar.pages : bar.total
    }

    private func column(_ bar: Bar, _ most: Int64) -> some View {
        let all = amount(bar)
        let full = all > 0 ? max(4, height * CGFloat(all) / CGFloat(most)) : 0
        let listened = pages ? 0 : bar.listened
        let color = Color(argb: palette.accent)
        return VStack(spacing: 2) {
            if listened > 0 {
                Stripes(color: color).frame(height: all > listened ? max(2, full * CGFloat(listened) / CGFloat(all)) : full)
            }
            if all > listened { color }
        }
        .frame(maxWidth: 28)
        .frame(height: full)
        .clipShape(UnevenRoundedRectangle(topLeadingRadius: 4, topTrailingRadius: 4))
        .opacity(chosen == nil || chosen == bar.first ? 1 : 0.45)
        .padding(.horizontal, bars.count > 12 ? 1 : 4)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
        .contentShape(.rect)
    }
}

private struct Dashes: Shape {
    func path(in rect: CGRect) -> Path {
        Path { path in
            path.move(to: CGPoint(x: rect.minX, y: rect.midY))
            path.addLine(to: CGPoint(x: rect.maxX, y: rect.midY))
        }
    }
}

private struct Stripes: View {
    let color: Color

    var body: some View {
        Canvas { context, size in
            context.fill(Path(CGRect(origin: .zero, size: size)), with: .color(color.opacity(0.35)))
            var lines = Path()
            for start in stride(from: -size.height, to: size.width, by: 6) {
                lines.move(to: CGPoint(x: start, y: size.height))
                lines.addLine(to: CGPoint(x: start + size.height, y: 0))
            }
            context.stroke(lines, with: .color(color), lineWidth: 2)
        }
    }
}

struct ListenedLegend: View {
    @Environment(\.palette) private var palette

    var body: some View {
        HStack(spacing: 16) {
            sign("Read") { Color(argb: palette.accent) }
            sign("Listened") { Stripes(color: Color(argb: palette.accent)) }
        }
        .accessibilityHidden(true)
    }

    private func sign(_ text: String, @ViewBuilder _ fill: () -> some View) -> some View {
        HStack(spacing: 6) {
            fill().frame(width: 12, height: 12).clipShape(.rect(cornerRadius: 3))
            Muted(text: text)
        }
    }
}

struct FactsGrid: View {
    let facts: [Fact]

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8, alignment: .topLeading), count: 2), alignment: .leading, spacing: 14) {
            ForEach(facts, id: \.name) { fact in
                VStack(alignment: .leading) {
                    Text(fact.value).font(.title3.weight(.semibold))
                    Muted(text: fact.name)
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}

struct PeriodPanel: View {
    let stats: Stats
    @State private var term = Term.week
    @State private var back: Int32 = 0
    @State private var pages = false
    @State private var chosen: Int64?

    var body: some View {
        let period = stats.period(term: term, back: back)
        let bar = period.bars.first { $0.first == chosen }
        Panel {
            Picker("Period", selection: $term) {
                ForEach(Term.allCases, id: \.self) { Text($0.label).tag($0) }
            }
            .pickerStyle(.segmented)
            HStack(spacing: 0) {
                turn("Earlier", "chevron.left", by: 1).disabled(back >= stats.back(term: term))
                Text(title(period)).fontWeight(.semibold).frame(maxWidth: .infinity)
                turn("Later", "chevron.right", by: -1).disabled(back == 0)
            }
            .padding(.vertical, 4)
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(headline(period, bar)).font(.title2.weight(.semibold))
                    Muted(text: bar.map(day) ?? (pages ? " " : period.change ?? " "))
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Picker("Unit", selection: $pages) {
                    Text("Time").tag(false)
                    Text("Pages").tag(true)
                }
                .pickerStyle(.segmented)
                .fixedSize()
            }
            BarsView(
                bars: period.bars,
                height: 128,
                pages: pages,
                goal: goal,
                chosen: chosen,
                label: label,
                describe: { "\(day($0)): \($0.text)" },
                onChoose: { chosen = chosen == $0 ? nil : $0 }
            )
            .padding(.top, 12)
            if !pages, period.bars.contains(where: { $0.listened > 0 }) { ListenedLegend().padding(.top, 10) }
            FactsGrid(facts: period.facts).padding(.top, 16)
        }
        .onChange(of: term) {
            back = 0
            chosen = nil
        }
    }

    private var goal: Int64 {
        if term == .year { return 0 }
        let kind: GoalKind = pages ? .pages : .minutes
        return stats.aims.first { $0.kind == kind }?.amount ?? 0
    }

    private func title(_ period: Period) -> String {
        switch term {
        case .week:
            let days = Date.FormatStyle.dateTime.day().month(.abbreviated)
            return "\(period.first.date(days)) – \(period.last.date(days))"
        case .month: return period.first.date(.dateTime.month(.wide).year())
        case .year: return period.first.date(.dateTime.year())
        }
    }

    private func headline(_ period: Period, _ bar: Bar?) -> String {
        if let bar { return pages ? count(bar.pages) : StatsKt.duration(seconds: bar.total) }
        return "\(pages ? count(Int64(period.averagePages)) : period.averageText) a day"
    }

    private func count(_ pages: Int64) -> String {
        pages == 1 ? "1 page" : "\(pages) pages"
    }

    private func day(_ bar: Bar) -> String {
        bar.first.date(term == .year ? .dateTime.month(.wide).year() : .dateTime.weekday(.wide).day().month(.wide))
    }

    private func label(_ index: Int, _ bar: Bar) -> String {
        switch term {
        case .week: bar.first.date(.dateTime.weekday(.narrow))
        case .month: index % 7 == 0 ? "\(index + 1)" : ""
        case .year: bar.first.date(.dateTime.month(.narrow))
        }
    }

    private func turn(_ name: String, _ image: String, by steps: Int32) -> some View {
        Button {
            back += steps
            chosen = nil
        } label: {
            Image(systemName: image).frame(width: 44, height: 44)
        }
        .accessibilityLabel(name)
    }
}

struct WeekdaysPanel: View {
    let stats: Stats

    var body: some View {
        Panel {
            Heading(title: "Days of the week", hint: stats.favorite)
            BarsView(
                bars: stats.weekdays,
                height: 88,
                label: { _, bar in bar.first.date(.dateTime.weekday(.narrow)) },
                describe: { "\($0.first.date(.dateTime.weekday(.wide))): \($0.text)" }
            )
            .padding(.top, 12)
            if stats.listened > 0 { ListenedLegend().padding(.top, 10) }
        }
    }
}

extension Int64 {
    func date(_ style: Date.FormatStyle) -> String {
        var style = style
        style.timeZone = .gmt
        return Date(timeIntervalSince1970: Double(self) * 86400).formatted(style)
    }
}
