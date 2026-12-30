import Shared
import SwiftUI

struct HomeView: View {
    @Binding var opened: [Route]
    let onLane: (Lane) -> Void
    let onInsights: () -> Void
    let onSignIn: () -> Void
    let onImports: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @Environment(\.colorScheme) private var scheme
    @State private var settles = false
    @State private var adds = false
    @State private var open: OpenBook?

    var body: some View {
        NavigationStack(path: $opened) {
            ScrollView {
                VStack(alignment: .leading, spacing: 24) {
                    if model.problem != nil || model.account?.signedIn == false {
                        ConnectionNotice(problem: model.problem, onSignIn: onSignIn).padding(.horizontal)
                    }
                    if !model.imports.isEmpty {
                        Button(ImportsKt.summary(imports: model.imports), action: onImports).padding(.horizontal)
                    }
                    ContinueRow(open: $open)
                    if let stats = model.stats, model.catalog.isToday(stats: stats) {
                        Button(action: onInsights) { TodayPanel(stats: stats) }
                            .buttonStyle(.plain)
                            .padding(.horizontal)
                    }
                    if let mark = model.remembered, let entry = model.catalog.find(id: mark.book) {
                        RememberedPanel(mark: mark, entry: entry, open: $open).padding(.horizontal)
                    }
                    ForEach(model.lanes, id: \.lane) { lined in
                        Strip(title: lined.lane.label, onAll: lined.lane.all == nil ? nil : { onLane(lined.lane) }) {
                            ForEach(lined.books, id: \.id) { BookLink(entry: $0).frame(width: 112) }
                        }
                    }
                }
                .padding(.bottom)
            }
            .overlay {
                if model.books == nil, model.problem == nil {
                    Loading()
                } else if model.books != nil, model.lanes.isEmpty {
                    Text("Your library is empty.").foregroundStyle(Color(argb: palette.muted))
                }
            }
            .background(Color(argb: palette.background))
            .navigationTitle("Home")
            .toolbar {
                if model.account?.isAdmin == true { Button("Add books", systemImage: "plus") { adds = true } }
                Button("Settings", systemImage: "gearshape") { settles = true }
            }
            .refreshable {
                await model.refresh()
                _ = try? await model.catalog.refreshStats()
            }
            .task { _ = try? await model.catalog.refreshStats() }
            .followsRoutes()
        }
        .fileImporter(isPresented: $adds, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case let .success(files) = result, !files.isEmpty { model.add(files) }
        }
        .task(id: model.resumes) {
            guard let id = model.resumes else { return }
            (settles, adds) = (false, false)
            for await entry in model.catalog.entry(id: id) {
                guard let entry else { continue }
                open = await model.open(entry, dark: scheme == .dark)
                model.resumes = nil
                return
            }
        }
        .sheet(isPresented: $settles) { SettingsView() }
        .fullScreenCover(item: $open) { OpenBookView(model: model, open: $0) }
    }
}

private struct RememberedPanel: View {
    let mark: Marking
    let entry: Entry
    @Binding var open: OpenBook?

    var body: some View {
        Panel {
            HStack(alignment: .firstTextBaseline) {
                Muted(text: "Highlight of the day").frame(maxWidth: .infinity, alignment: .leading)
                NavigationLink("See all", value: Route.highlights)
                    .font(.subheadline)
                    .foregroundStyle(.tint)
                    .accessibilityLabel("See all: Highlights")
            }
            MarkButton(mark: mark, entry: entry, open: $open) {
                VStack(alignment: .leading, spacing: 10) {
                    Quoted(mark: mark, lines: 6)
                    if let note = mark.note { Text(note).font(.subheadline).lineLimit(3) }
                    Muted(text: ([entry.title] + entry.authors).joined(separator: ", ")).lineLimit(1)
                }
            }
            .padding(.top, 10)
        }
    }
}

private struct TodayPanel: View {
    let stats: Stats

    var body: some View {
        let week = stats.period(term: .week, back: 0)
        Panel {
            ViewThatFits(in: .horizontal) {
                HStack(spacing: 0) {
                    today(week)
                    Spacer(minLength: 16)
                    bars(week)
                }
                VStack(alignment: .leading, spacing: 12) {
                    today(week)
                    bars(week)
                }
            }
        }
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private func today(_ week: Period) -> some View {
        let goal = stats.daily
        let seconds = week.bars.last { !$0.isAhead }?.total ?? 0
        return HStack(spacing: 16) {
            if let goal { Ring(goal: goal) }
            VStack(alignment: .leading, spacing: 2) {
                Muted(text: "Today")
                Text(goal?.doneText ?? StatsKt.duration(seconds: seconds)).font(.title3.weight(.semibold))
                if let goal { Muted(text: "of \(goal.text)") }
                if stats.streak > 0 { Muted(text: stats.streak == 1 ? "1 day in a row" : "\(stats.streak) days in a row") }
            }
        }
    }

    private func bars(_ week: Period) -> some View {
        BarsView(bars: week.bars, height: 52, label: { _, bar in bar.first.date(.dateTime.weekday(.narrow)) }).frame(width: 132)
    }
}
