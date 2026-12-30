import Shared
import SwiftUI

struct StatsView: View {
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var edits = false

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(spacing: 14) {
                    ConnectionNotice(problem: model.problem, onSignIn: onSignIn)
                    if let stats = model.stats { numbers(stats) } else { kept }
                }
                .padding(.horizontal)
                .padding(.bottom)
            }
            .overlay {
                if model.stats == nil, model.problem == nil { Loading() }
            }
            .background(Color(argb: palette.background))
            .navigationTitle("Insights")
            .toolbar {
                Button("Edit goals") { edits = true }.disabled(model.stats == nil)
            }
            .refreshable { _ = try? await model.catalog.refreshStats() }
            .task { _ = try? await model.catalog.refreshStats() }
            .followsRoutes()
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
            more("Words", due > 0 ? "\(all) · \(due) to practise" : all)
        }
        .buttonStyle(.plain)
    }

    @ViewBuilder private var kept: some View {
        if !model.words.isEmpty { words }
        if !model.highlights.isEmpty {
            NavigationLink(value: Route.highlights) {
                more("Highlights", HighlightsKt.counted(books: model.highlights))
            }
            .buttonStyle(.plain)
        }
    }

    private func more(_ title: String, _ text: String) -> some View {
        Panel {
            HStack {
                VStack(alignment: .leading) {
                    Text(title).font(.headline)
                    Muted(text: text)
                }
                Spacer()
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Color(argb: palette.muted))
            }
        }
    }

    @ViewBuilder private func numbers(_ stats: Stats) -> some View {
        GoalsPanel(goals: stats.aims.filter { $0.isSet })
        if stats.days.isEmpty {
            Text("No reading time yet. It appears once you have read in a book.")
                .foregroundStyle(Color(argb: palette.muted))
                .multilineTextAlignment(.center)
                .padding(.vertical, 24)
        } else {
            PeriodPanel(stats: stats)
            MonthPanel(stats: stats)
            WeekdaysPanel(stats: stats)
        }
        kept
        RankingPanel(title: "Most read books", books: stats.books.map {
            Ranked(fact: $0.fact, amount: $0.seconds, known: $0.entry, entry: model.catalog.find(id: $0.bookId))
        })
        RankingPanel(title: "Most listened audiobooks", books: stats.audiobooks.map {
            Ranked(fact: $0.fact, amount: $0.listened, known: $0.entry, entry: model.catalog.find(heard: $0))
        })
        if !stats.days.isEmpty { allTime(stats) }
        if !stats.devices.isEmpty { devices(stats.devices) }
        if !stats.finished.isEmpty { finished(stats.finished) }
    }

    private func allTime(_ stats: Stats) -> some View {
        Panel {
            Heading(title: "All time")
            FactsGrid(facts: stats.totals + stats.records).padding(.top, 12)
            if !stats.years.isEmpty {
                Heading(title: "Years").padding(.top, 20)
                ForEach(stats.years, id: \.year) { FactLine(name: $0.fact.name, value: $0.fact.value) }
            }
        }
    }

    private func devices(_ devices: [DeviceRead]) -> some View {
        Panel {
            Heading(title: "Devices")
            ForEach(devices, id: \.name) { device in
                let last = device.lastDay.map { "last read \($0.int64Value.date(.dateTime.day().month(.abbreviated)))" }
                FactLine(name: device.name, value: [device.text, device.recentText, last].compactMap { $0 }.joined(separator: " · "))
            }
        }
    }

    private func finished(_ books: [Finished]) -> some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("Finished books")
                .font(.headline)
                .foregroundStyle(Color(argb: palette.ink))
                .accessibilityAddTraits(.isHeader)
                .padding(.top, 6)
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 14, alignment: .top)], spacing: 20) {
                ForEach(books, id: \.bookId) { book in
                    let entry = model.catalog.find(id: book.bookId)
                    NavigationLink(value: Route.book(book.bookId)) {
                        VStack(alignment: .leading, spacing: 2) {
                            CoverView(entry: entry ?? book.entry).padding(.bottom, 4)
                            Text(book.name)
                                .font(.subheadline.weight(.semibold))
                                .foregroundStyle(Color(argb: palette.ink))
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

private struct FactLine: View {
    let name: String
    let value: String

    var body: some View {
        VStack(alignment: .leading) {
            Text(name).lineLimit(1)
            Muted(text: value)
        }
        .accessibilityElement(children: .combine)
        .padding(.top, 10)
    }
}

private struct Ranked {
    let fact: Fact
    let amount: Int64
    let known: Entry
    let entry: Entry?
}

private struct RankingPanel: View {
    let title: String
    let books: [Ranked]
    @Environment(\.palette) private var palette
    @State private var showsAll = false

    var body: some View {
        let most = max(books.map(\.amount).max() ?? 1, 1)
        if !books.isEmpty {
            Panel {
                Heading(title: title)
                ForEach(books.prefix(showsAll ? books.count : 3), id: \.known.id) { book in
                    NavigationLink(value: Route.book(book.entry?.id ?? 0)) { line(book, Double(book.amount) / Double(most)) }
                        .buttonStyle(.plain)
                        .disabled(book.entry == nil)
                        .padding(.top, 12)
                }
                if books.count > 3 {
                    Button(showsAll ? "Show less" : "Show more") { showsAll.toggle() }.buttonStyle(.borderless).padding(.top, 14)
                }
            }
        }
    }

    private func line(_ book: Ranked, _ part: Double) -> some View {
        HStack(spacing: 12) {
            CoverView(entry: book.entry ?? book.known, titled: false).frame(width: 40)
            VStack(alignment: .leading, spacing: 5) {
                Text(book.fact.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                Capsule()
                    .fill(Color(argb: palette.accent))
                    .frame(height: 4)
                    .scaleEffect(x: max(part, 0.02), anchor: .leading)
                Muted(text: book.fact.value)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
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

    var body: some View {
        VStack(spacing: 0) {
            Ring(goal: goal).padding(.bottom, 8)
            Text(goal.doneText).fontWeight(.semibold)
            Muted(text: "of \(goal.text)")
            Muted(text: goal.kind.period)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .accessibilityElement(children: .combine)
    }
}

struct Ring: View {
    let goal: Goal
    @Environment(\.palette) private var palette

    var body: some View {
        ZStack {
            Circle().stroke(Color(argb: palette.line), lineWidth: 7)
            if goal.part > 0 {
                Circle()
                    .trim(from: 0, to: CGFloat(goal.part))
                    .stroke(Color(argb: palette.accent), style: StrokeStyle(lineWidth: 7, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            }
            if goal.isReached {
                Image(systemName: "checkmark")
                    .font(.title3.bold())
                    .foregroundStyle(Color(argb: palette.accent))
                    .accessibilityLabel("Goal reached")
            }
        }
        .frame(width: 57, height: 57)
        .padding(4)
    }
}

private struct MonthPanel: View {
    let stats: Stats
    @Environment(\.palette) private var palette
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
        .buttonStyle(.borderless)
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
        let accent = Color(argb: palette.accent)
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
    @Environment(\.palette) private var palette

    var body: some View {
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
