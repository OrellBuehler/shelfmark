import Shared
import SwiftUI

struct StatsView: View {
    let onBrowse: (Pick) -> Void
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @State private var edits = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    ConnectionNotice(problem: model.problem, onSignIn: onSignIn)
                    if !model.words.isEmpty { words }
                    if let stats = model.stats { numbers(stats) }
                }
                .padding(.horizontal)
                .padding(.bottom)
            }
            .overlay {
                if model.stats == nil, model.problem == nil { Loading() }
            }
            .background(Color(argb: scheme.palette.background))
            .navigationTitle("Statistics")
            .toolbar {
                Button("Edit goals") { edits = true }.disabled(model.stats == nil)
            }
            .refreshable { _ = try? await model.catalog.refreshStats() }
            .task { _ = try? await model.catalog.refreshStats() }
            .opensBooks(onBrowse)
        }
        .sheet(isPresented: $edits) {
            GoalsView(before: model.stats?.aims ?? []) { goals in
                edits = false
                if !goals.isEmpty { Task { _ = try? await model.catalog.setGoals(goals: goals) } }
            }
        }
    }

    private var words: some View {
        let due = model.catalog.due().count
        let all = model.words.count == 1 ? "1 word looked up" : "\(model.words.count) words looked up"
        return NavigationLink { WordsView() } label: {
            Panel {
                HStack {
                    VStack(alignment: .leading) {
                        Text("Words").font(.headline)
                        Muted(text: due > 0 ? "\(all) · \(due) to practise" : all)
                    }
                    Spacer()
                    Image(systemName: "chevron.right")
                        .font(.footnote.weight(.semibold))
                        .foregroundStyle(Color(argb: scheme.palette.muted))
                }
            }
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder private func numbers(_ stats: Stats) -> some View {
        GoalsPanel(goals: stats.aims.filter { $0.isSet })
        if stats.days.isEmpty {
            Text("No reading time yet. It appears once you have read in a book.")
                .foregroundStyle(Color(argb: scheme.palette.muted))
                .multilineTextAlignment(.center)
                .padding(.vertical, 24)
        } else {
            totals(stats.totals)
            MonthPanel(stats: stats)
            MonthsPanel(months: stats.months)
        }
        FactsPanel(title: "Most read books", facts: stats.books.map { $0.fact })
        FactsPanel(title: "Most listened audiobooks", facts: stats.audiobooks.map { $0.fact })
        FactsPanel(title: "Years", facts: stats.years.map { $0.fact })
        FactsPanel(title: "Devices", facts: stats.devices.map { $0.fact })
        if !stats.finished.isEmpty { finished(stats.finished) }
    }

    private func totals(_ totals: [Fact]) -> some View {
        Panel {
            VStack(spacing: 14) {
                ForEach(Array(stride(from: 0, to: totals.count, by: 2)), id: \.self) { start in
                    HStack(alignment: .top, spacing: 8) {
                        ForEach(start ..< start + 2, id: \.self) { index in
                            if index < totals.count { total(totals[index]) } else { Spacer().frame(maxWidth: .infinity) }
                        }
                    }
                }
            }
        }
    }

    private func total(_ fact: Fact) -> some View {
        VStack(alignment: .leading) {
            Text(fact.value).font(.title3.weight(.semibold))
            Muted(text: fact.name)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
    }

    private func finished(_ books: [Finished]) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Finished books")
                .font(.headline)
                .foregroundStyle(Color(argb: scheme.palette.ink))
                .accessibilityAddTraits(.isHeader)
                .padding(.top, 6)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 14, alignment: .top)], spacing: 20) {
                ForEach(books, id: \.bookId) { book in
                    let entry = model.catalog.find(id: book.bookId)
                    NavigationLink(value: book.bookId) {
                        VStack(alignment: .leading, spacing: 2) {
                            CoverView(entry: entry ?? book.entry).padding(.bottom, 4)
                            Text(book.name)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(Color(argb: scheme.palette.ink))
                            Muted(text: book.day.date(.dateTime.day().month(.abbreviated).year()))
                        }
                        .lineLimit(1)
                        .contentShape(.rect)
                    }
                    .buttonStyle(.plain)
                    .disabled(entry == nil)
                }
            }
        }
    }
}

private struct Panel<Content: View>: View {
    @ViewBuilder let content: Content
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .foregroundStyle(Color(argb: scheme.palette.ink))
            .frame(maxWidth: 520, alignment: .leading)
            .padding(16)
            .frame(maxWidth: .infinity)
            .background(Color(argb: scheme.palette.surface), in: .rect(cornerRadius: 16))
    }
}

private struct Muted: View {
    let text: String
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Text(text)
            .font(.footnote)
            .foregroundStyle(Color(argb: scheme.palette.muted))
    }
}

private struct FactsPanel: View {
    let title: String
    let facts: [Fact]

    var body: some View {
        if !facts.isEmpty {
            Panel {
                Text(title).font(.headline).accessibilityAddTraits(.isHeader)
                ForEach(facts.indices, id: \.self) { index in
                    VStack(alignment: .leading) {
                        Text(facts[index].name).lineLimit(1)
                        Muted(text: facts[index].value)
                    }
                    .accessibilityElement(children: .combine)
                    .padding(.top, 10)
                }
            }
        }
    }
}

private struct GoalsPanel: View {
    let goals: [Goal]

    var body: some View {
        Panel {
            if goals.isEmpty {
                Muted(text: "No goals yet. Set a time, pages, days or books.")
            } else {
                VStack(spacing: 16) {
                    ForEach(Array(stride(from: 0, to: goals.count, by: 3)), id: \.self) { start in
                        HStack(alignment: .top, spacing: 8) {
                            ForEach(goals[start ..< min(start + 3, goals.count)], id: \.kind) { GoalRing(goal: $0) }
                        }
                    }
                }
            }
        }
    }
}

private struct GoalRing: View {
    let goal: Goal
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        VStack(spacing: 0) {
            ZStack {
                Circle().stroke(Color(argb: scheme.palette.line), lineWidth: 7)
                if goal.part > 0 {
                    Circle()
                        .trim(from: 0, to: CGFloat(goal.part))
                        .stroke(Color(argb: scheme.palette.accent), style: StrokeStyle(lineWidth: 7, lineCap: .round))
                        .rotationEffect(.degrees(-90))
                }
                if goal.isReached {
                    Image(systemName: "checkmark")
                        .font(.title3.bold())
                        .foregroundStyle(Color(argb: scheme.palette.accent))
                        .accessibilityLabel("Goal reached")
                }
            }
            .frame(width: 57, height: 57)
            .padding(.top, 4)
            .padding(.bottom, 12)
            Text(goal.doneText).fontWeight(.semibold)
            Muted(text: "of \(goal.text)")
            Muted(text: goal.kind.period)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
    }
}

private struct MonthPanel: View {
    let stats: Stats
    @Environment(\.colorScheme) private var scheme
    @State private var back: Int32 = 0
    @State private var chosen: Int64?

    var body: some View {
        let sheet = stats.sheet(back: back)
        let cell = sheet.cells.first { $0.day == chosen }
        Panel {
            HStack(spacing: 0) {
                Text(sheet.first.date(.dateTime.month(.wide).year())).font(.headline).accessibilityAddTraits(.isHeader)
                Spacer()
                turn("Previous month", "chevron.left", by: 1).disabled(back >= stats.monthsBack)
                turn("Next month", "chevron.right", by: -1).disabled(back == 0)
            }
            Muted(text: cell.map { "\($0.title): \($0.text)" } ?? sheet.text)
            weekdays.padding(.top, 12)
            days(sheet).padding(.top, 6)
            legend(sheet).padding(.top, 14)
        }
    }

    private func turn(_ name: String, _ image: String, by months: Int32) -> some View {
        Button {
            back += months
            chosen = nil
        } label: {
            Image(systemName: image).frame(width: 44, height: 44)
        }
        .accessibilityLabel(name)
    }

    private var weekdays: some View {
        let names = Calendar.current.veryShortStandaloneWeekdaySymbols
        return HStack(spacing: 4) {
            ForEach(1 ..< 8, id: \.self) { day in
                Muted(text: names[day % 7]).frame(maxWidth: .infinity)
            }
        }
        .accessibilityHidden(true)
    }

    private func days(_ sheet: Sheet) -> some View {
        let blanks = Int(sheet.blanks)
        let cells = sheet.cells
        let hasGoal = stats.hasDailyGoal
        return VStack(spacing: 4) {
            ForEach(Array(stride(from: -blanks, to: cells.count, by: 7)), id: \.self) { start in
                HStack(spacing: 4) {
                    ForEach(start ..< start + 7, id: \.self) { index in
                        if cells.indices.contains(index) {
                            let cell = cells[index]
                            DayCell(cell: cell, hasGoal: hasGoal, isChosen: cell.day == chosen) {
                                chosen = cell.day == chosen ? nil : cell.day
                            }
                        } else {
                            Color.clear.frame(height: 44)
                        }
                    }
                }
            }
        }
    }

    private func legend(_ sheet: Sheet) -> some View {
        let accent = Color(argb: scheme.palette.accent)
        return HStack(spacing: 16) {
            if stats.hasDailyGoal { sign("Goal reached", accent) }
            sign("Read", stats.hasDailyGoal ? accent.opacity(0.45) : accent)
            if sheet.cells.contains(where: { !$0.finished.isEmpty }) {
                HStack(spacing: 6) {
                    Circle().frame(width: 5, height: 5)
                    Muted(text: "Book finished")
                }
            }
        }
        .accessibilityHidden(true)
    }

    private func sign(_ text: String, _ color: Color) -> some View {
        HStack(spacing: 6) {
            RoundedRectangle(cornerRadius: 3).fill(color).frame(width: 12, height: 12)
            Muted(text: text)
        }
    }
}

private struct DayCell: View {
    let cell: Cell
    let hasGoal: Bool
    let isChosen: Bool
    let onChoose: () -> Void
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let palette = scheme.palette
        let isStrong = cell.read != nil && (!hasGoal || cell.read?.met?.boolValue == true)
        let ink = Color(argb: isStrong ? palette.onAccent : cell.isAhead ? palette.line : palette.ink)
        Button(action: onChoose) {
            Text("\(cell.number)")
                .font(.subheadline)
                .foregroundStyle(ink)
                .frame(maxWidth: .infinity)
                .frame(height: 44)
                .overlay(alignment: .bottom) {
                    if !cell.finished.isEmpty { Circle().fill(ink).frame(width: 5, height: 5).padding(.bottom, 4) }
                }
                .background(Color(argb: palette.accent).opacity(isStrong ? 1 : cell.read == nil ? 0 : 0.45), in: .rect(cornerRadius: 10))
                .overlay {
                    if isChosen { RoundedRectangle(cornerRadius: 10).strokeBorder(Color(argb: palette.ink), lineWidth: 2) }
                }
                .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(cell.isAhead)
        .accessibilityLabel("\(cell.title): \(cell.text)")
        .accessibilityAddTraits(isChosen ? .isSelected : [])
    }
}

private struct MonthsPanel: View {
    let months: [MonthRead]
    @Environment(\.colorScheme) private var scheme
    @State private var chosen: Int64?

    var body: some View {
        let shown = months.first { $0.first == chosen }
        if let most = months.max(by: { $0.total < $1.total }), most.total > 0 {
            Panel {
                Text("Time per month").font(.headline).accessibilityAddTraits(.isHeader)
                Muted(text: shown.map { "\($0.title): \($0.text)" } ?? "Most in \(most.title): \(StatsKt.duration(seconds: most.total))")
                HStack(alignment: .bottom, spacing: 0) {
                    ForEach(months, id: \.first) { month in bar(month, Double(month.total) / Double(most.total)) }
                }
                .frame(height: 112)
                .padding(.top, 16)
                Rectangle().fill(Color(argb: scheme.palette.line)).frame(height: 1)
                HStack(spacing: 0) {
                    ForEach(months, id: \.first) { month in
                        Muted(text: month.first.date(.dateTime.month(.narrow))).frame(maxWidth: .infinity)
                    }
                }
                .padding(.top, 4)
                .accessibilityHidden(true)
                if months.contains(where: { $0.listened > 0 }) {
                    HStack(spacing: 16) {
                        sign("Read") { Color(argb: scheme.palette.accent) }
                        sign("Listened") { Stripes(color: Color(argb: scheme.palette.accent)) }
                    }
                    .padding(.top, 10)
                    .accessibilityHidden(true)
                }
            }
        }
    }

    private func sign(_ text: String, @ViewBuilder _ fill: () -> some View) -> some View {
        HStack(spacing: 6) {
            fill().frame(width: 12, height: 12).clipShape(.rect(cornerRadius: 3))
            Muted(text: text)
        }
    }

    private func bar(_ month: MonthRead, _ part: Double) -> some View {
        let isFaded = chosen != nil && chosen != month.first
        return Button { chosen = chosen == month.first ? nil : month.first } label: {
            let height = part > 0 ? max(4, 112 * part) : 0
            let color = Color(argb: scheme.palette.accent)
            VStack(spacing: 2) {
                if month.listened > 0 {
                    Stripes(color: color).frame(height: month.seconds > 0 ? max(2, height * Double(month.listened) / Double(month.total)) : height)
                }
                if month.seconds > 0 { color }
            }
            .frame(maxWidth: 24)
            .frame(height: height)
            .clipShape(UnevenRoundedRectangle(topLeadingRadius: 4, topTrailingRadius: 4))
            .opacity(isFaded ? 0.45 : 1)
            .padding(.horizontal, 4)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottom)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .accessibilityLabel("\(month.title): \(month.text)")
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

private struct GoalsView: View {
    let before: [Goal]
    let onDone: ([Goal]) -> Void
    @State private var goals: [Goal]

    init(before: [Goal], onDone: @escaping ([Goal]) -> Void) {
        self.before = before
        self.onDone = onDone
        _goals = State(initialValue: before)
    }

    var body: some View {
        NavigationStack {
            Form {
                ForEach(goals, id: \.kind) { goal in
                    Stepper {
                        VStack(alignment: .leading) {
                            Text(goal.kind.label)
                            Text(goal.text).font(.subheadline).foregroundStyle(.secondary)
                        }
                    } onIncrement: {
                        change(goal.more())
                    } onDecrement: {
                        change(goal.less())
                    }
                }
            }
            .navigationTitle("Goals")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { onDone([]) } }
                ToolbarItem(placement: .confirmationAction) { Button("Save") { onDone(goals.filter { !before.contains($0) }) } }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func change(_ goal: Goal) {
        goals = goals.map { $0.kind == goal.kind ? goal : $0 }
    }
}

private extension Cell {
    var title: String { day.date(.dateTime.day().month(.wide)) }
}

private extension MonthRead {
    var title: String { first.date(.dateTime.month(.wide).year()) }
}

private extension Int64 {
    func date(_ style: Date.FormatStyle) -> String {
        var style = style
        style.timeZone = .gmt
        return Date(timeIntervalSince1970: Double(self) * 86400).formatted(style)
    }
}
