import Shared
import SwiftUI

private enum Part {
    case forYou, popular, wishlist
}

private struct Chosen: Identifiable {
    let id: String
}

struct DiscoverView: View {
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @State private var opened = NavigationPath()
    @State private var type = Scope.all
    @State private var part = Part.forYou
    @State private var search = ""
    @State private var chosen: Chosen?
    @State private var problem: Problem?

    var body: some View {
        NavigationStack(path: $opened) {
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 24) {
                    VStack(spacing: 12) {
                        if model.hits == nil {
                            Picker("Discover", selection: $part) {
                                Text("For you").tag(Part.forYou)
                                Text("Popular").tag(Part.popular)
                                Text("Wishlist").tag(Part.wishlist)
                            }
                            .pickerStyle(.segmented)
                        }
                        TypePicker(type: $type)
                    }
                    .padding(.horizontal)
                    if let hits = model.hits {
                        results(hits)
                    } else {
                        if problem != nil || model.account?.signedIn == false {
                            ConnectionNotice(problem: problem, onSignIn: onSignIn).padding(.horizontal)
                        }
                        if part == .wishlist { wishlist } else { ideas }
                    }
                }
                .padding(.bottom)
            }
            .background(Color(argb: palette.background))
            .navigationTitle("Discover")
            .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Title or author")
            .autocorrectionDisabled()
            .onSubmit(of: .search) { run(search) }
            .onChange(of: search) { if search.isEmpty { run("") } }
            .onChange(of: model.hits?.search, initial: true) { _, found in if let found { search = found } }
            .toolbar { countries }
            .refreshable {
                await refresh()
                if let hits = model.hits { try? await model.catalog.discover.search(text: hits.search) }
            }
            .task { if model.ideas == nil { await refresh() } }
            .navigationDestination(for: ListRoute.self) { TipsView(id: $0.id, type: $type) { chosen = Chosen(id: $0.key) } }
            .followsRoutes()
        }
        .sheet(item: $chosen) { chosen in
            TipView(id: chosen.id) { book in
                self.chosen = nil
                opened = NavigationPath([Route.book(book)])
            }
            .tint(Color(argb: palette.accent))
        }
    }

    @ViewBuilder private var countries: some View {
        if let name = model.countries.first(where: { $0.code == model.country })?.name {
            Menu(model.country.uppercased()) {
                Picker("Charts and stores", selection: Binding(get: { model.country }, set: { choose($0) })) {
                    ForEach(model.countries, id: \.code) { Text($0.name).tag($0.code) }
                }
            }
            .accessibilityLabel("Charts and stores for \(name)")
        }
    }

    @ViewBuilder private var ideas: some View {
        let personal = part == .forYou
        if let all = model.ideas {
            let shown = all.filter { idea in
                idea.isPersonal == personal && !((personal || type != .all) && idea.tips?.contains { type.has(tip: $0) } == false)
            }
            ForEach(shown, id: \.id) { idea in
                IdeaRow(idea: idea, type: type) { chosen = Chosen(id: $0.key) }
            }
            if shown.isEmpty {
                Hint(text: "Nothing to suggest right now. Suggestions come from your series, the books you rated or finished, "
                    + "and the authors and tags in your library.")
            }
        } else if problem == nil {
            Loading().frame(maxWidth: .infinity).padding(.vertical, 48)
        }
    }

    @ViewBuilder private var wishlist: some View {
        let wanted = model.wishes.filter { $0.wish == .wanted && $0.owned == nil && type.has(tip: $0) }
        let hidden = model.wishes.filter { $0.wish == .hidden && type.has(tip: $0) }
        if wanted.isEmpty {
            Hint(text: "Your wishlist is empty. Pick a book on the other tabs and choose “Want to read” "
                + "to keep it here until it is in your library.")
        } else {
            grid(wanted)
        }
        if !hidden.isEmpty {
            Heading(title: "Not interested", hint: "These are left out of every list. Select one to bring it back.")
                .padding(.horizontal)
            grid(hidden).opacity(0.7)
        }
    }

    @ViewBuilder private func results(_ hits: Hits) -> some View {
        if hits.problem != nil {
            Failed(text: "The search did not work.") { run(hits.search) }
        } else if let tips = hits.tips?.filter({ type.has(tip: $0) }) {
            if tips.isEmpty { Hint(text: "Nothing found. Try fewer words, or the author's name on its own.") }
            grid(tips)
        } else {
            Loading().frame(maxWidth: .infinity).padding(.vertical, 48)
        }
    }

    private func grid(_ tips: [Tip]) -> some View {
        TipsGrid(tips: tips) { chosen = Chosen(id: $0.key) }.padding(.horizontal)
    }

    private func run(_ text: String) {
        Task { try? await model.catalog.discover.search(text: text) }
    }

    private func choose(_ country: String) {
        Task { problem = try? await model.catalog.discover.choose(country: country) }
    }

    private func refresh() async {
        problem = try? await model.catalog.discover.refresh()
    }
}

private struct Hint: View {
    let text: String
    @Environment(\.palette) private var palette

    var body: some View {
        Text(text)
            .foregroundStyle(Color(argb: palette.muted))
            .multilineTextAlignment(.center)
            .frame(maxWidth: .infinity)
            .padding(.horizontal, 24)
            .padding(.vertical, 48)
    }
}

private struct ListRoute: Hashable {
    let id: String
}

private struct TypePicker: View {
    @Binding var type: Scope

    var body: some View {
        Picker("Show", selection: $type) {
            ForEach(Scope.allCases, id: \.self) { Text($0.label).tag($0) }
        }
        .pickerStyle(.segmented)
    }
}

private struct TipsGrid: View {
    let tips: [Tip]
    let onChoose: (Tip) -> Void

    var body: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 14, alignment: .top)], spacing: 20) {
            ForEach(tips, id: \.key) { tip in
                TipCell(tip: tip) { onChoose(tip) }
            }
        }
    }
}

private struct TipsView: View {
    let id: String
    @Binding var type: Scope
    let onChoose: (Tip) -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette

    var body: some View {
        let idea = model.ideas?.first { $0.id == id }
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if let reason = idea?.reason { Muted(text: reason) }
                TypePicker(type: $type)
                TipsGrid(tips: (idea?.tips ?? []).filter { type.has(tip: $0) }, onChoose: onChoose)
            }
            .padding([.horizontal, .bottom])
        }
        .background(Color(argb: palette.background))
        .navigationTitle(idea?.title ?? "")
        .navigationBarTitleDisplayMode(.inline)
    }
}

private struct Failed: View {
    let text: String
    let onRetry: () -> Void
    @Environment(\.palette) private var palette

    var body: some View {
        HStack {
            Text(text).font(.subheadline).frame(maxWidth: .infinity, alignment: .leading)
            Button("Try again", action: onRetry).fontWeight(.semibold)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .foregroundStyle(Color(argb: palette.softInk))
        .background(Color(argb: palette.soft), in: .rect(cornerRadius: 12))
        .padding(.horizontal)
    }
}

private struct IdeaRow: View {
    let idea: Idea
    let type: Scope
    let onChoose: (Tip) -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette

    var body: some View {
        let tips = idea.tips?.filter { type.has(tip: $0) }
        VStack(alignment: .leading, spacing: 10) {
            HStack(alignment: .firstTextBaseline) {
                Heading(title: idea.title, hint: idea.reason).frame(maxWidth: .infinity, alignment: .leading)
                if tips?.isEmpty == false {
                    NavigationLink("See all", value: ListRoute(id: idea.id))
                        .font(.subheadline)
                        .accessibilityLabel("See all: \(idea.title)")
                }
            }
            .padding(.horizontal)
            if tips == nil, idea.problem != nil {
                Failed(text: "This list could not be loaded.", onRetry: load)
            } else if tips?.isEmpty == true {
                Text("Nothing new here. Everything on this list is already in your library or hidden.")
                    .font(.subheadline)
                    .foregroundStyle(Color(argb: palette.muted))
                    .padding(.horizontal)
            } else {
                ScrollView(.horizontal) {
                    LazyHStack(alignment: .top, spacing: 14) {
                        if let tips {
                            ForEach(tips, id: \.key) { tip in
                                TipCell(tip: tip) { onChoose(tip) }.frame(width: 112)
                            }
                        } else {
                            ForEach(0 ..< 6, id: \.self) { _ in placeholder }
                        }
                    }
                    .padding(.horizontal)
                }
                .scrollIndicators(.hidden)
                .scrollDisabled(tips == nil)
            }
        }
        .onChange(of: idea.tips == nil && idea.problem == nil, initial: true) { _, waits in
            if waits { load() }
        }
    }

    private var placeholder: some View {
        VStack(alignment: .leading, spacing: 8) {
            RoundedRectangle(cornerRadius: 8).frame(width: 112, height: 168)
            Capsule().frame(width: 90, height: 12)
        }
        .foregroundStyle(Color(argb: palette.line))
        .accessibilityHidden(true)
    }

    private func load() {
        Task { try? await model.catalog.discover.load(idea: idea) }
    }
}

private struct TipCell: View {
    let tip: Tip
    let onChoose: () -> Void
    @Environment(\.palette) private var palette

    var body: some View {
        Button(action: onChoose) {
            VStack(alignment: .leading, spacing: 2) {
                TipCover(tip: tip)
                    .overlay(alignment: .topTrailing) {
                        if tip.owned != nil {
                            mark("checkmark", "In your library")
                        } else if tip.wish == .wanted {
                            mark("bookmark.fill", "On your wishlist")
                        }
                    }
                    .overlay(alignment: .bottomTrailing) { if tip.isFree { badge("Free") } }
                    .overlay(alignment: .bottomLeading) { if tip.isAudiobook { badge("Audio") } }
                    .padding(.bottom, 4)
                Text(tip.title)
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(Color(argb: palette.ink))
                Text(tip.byline)
                    .font(.caption)
                    .foregroundStyle(Color(argb: palette.muted))
            }
            .lineLimit(1)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    private func mark(_ image: String, _ label: String) -> some View {
        Image(systemName: image)
            .font(.caption2.bold())
            .foregroundStyle(Color(argb: palette.onAccent))
            .frame(width: 24, height: 24)
            .background(Color(argb: palette.accent), in: .circle)
            .padding(6)
            .accessibilityLabel(label)
    }

    private func badge(_ text: String) -> some View {
        Text(text)
            .font(.caption2.weight(.medium))
            .foregroundStyle(Color(argb: palette.onAccent))
            .padding(.horizontal, 8)
            .padding(.vertical, 2)
            .background(Color(argb: palette.accent), in: .capsule)
            .padding(6)
    }
}

private struct TipView: View {
    let id: String
    let onOpen: (Int64) -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var adds = false
    @State private var fails = false

    var body: some View {
        let tip = model.catalog.discover.tip(key: id)
        NavigationStack {
            ScrollView {
                if let tip {
                    VStack(spacing: 16) {
                        TipCover(tip: tip)
                            .frame(width: 150)
                            .shadow(color: .black.opacity(0.25), radius: 12, y: 6)
                        heading(tip)
                        choices(tip)
                        subjects(tip.subjects)
                        Text(text)
                            .textSelection(.enabled)
                            .foregroundStyle(Color(argb: palette.ink))
                            .frame(maxWidth: 640, alignment: .leading)
                        shops(tip.links)
                    }
                    .padding(.horizontal, 24)
                    .padding(.bottom, 24)
                    .frame(maxWidth: .infinity)
                }
            }
            .background(Color(argb: palette.background))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .task {
            guard let tip else { return }
            text = tip.text
            text = (try? await model.catalog.discover.text(tip: tip)) ?? tip.text
        }
        .alert("The server can't be reached. Nothing was saved.", isPresented: $fails) {}
    }

    private func heading(_ tip: Tip) -> some View {
        let muted = Color(argb: palette.muted)
        let facts: [String?] = [
            tip.year.map { "\($0)" },
            tip.isAudiobook ? "Audiobook" : "Ebook",
            tip.rating.map { "★ \($0.doubleValue.formatted(.number.precision(.fractionLength(1))))" },
        ]
        return VStack(spacing: 6) {
            Text(tip.title)
                .font(.title2.bold())
                .foregroundStyle(Color(argb: palette.ink))
            Text(tip.byline).foregroundStyle(Color(argb: palette.ink))
            if !tip.narrators.isEmpty { Text("Narrated by \(tip.narrators.joined(separator: ", "))").foregroundStyle(muted) }
            if let place = tip.place { Text(place).foregroundStyle(muted) }
            Text(facts.compactMap { $0 }.joined(separator: " · ")).font(.footnote).foregroundStyle(muted)
        }
        .multilineTextAlignment(.center)
    }

    private func choices(_ tip: Tip) -> some View {
        VStack(spacing: 12) {
            if let owned = tip.owned {
                wide("Show in your library") { onOpen(owned.int64Value) }
            }
            if tip.isFree, model.account?.isAdmin == true {
                wide(adds ? "Adding…" : "Add to library") {
                    adds = true
                    change {
                        defer { adds = false }
                        return try await model.catalog.discover.add(tip: tip)
                    }
                }
                .disabled(adds)
                Text("A free EPUB from Project Gutenberg. It is in the public domain in the USA.")
                    .font(.footnote)
                    .foregroundStyle(Color(argb: palette.muted))
                    .multilineTextAlignment(.center)
            }
            if tip.wish == .hidden {
                wide("Suggest again") { mark(tip, nil) }
            } else if tip.owned == nil {
                if tip.wish == .wanted {
                    wide("On your wishlist", image: "bookmark.fill") { mark(tip, nil) }
                } else {
                    Button { mark(tip, .wanted) } label: {
                        Text("Want to read")
                            .fontWeight(.semibold)
                            .foregroundStyle(Color(argb: palette.onAccent))
                            .frame(maxWidth: .infinity)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.large)
                }
                Button("Not interested") { mark(tip, .hidden) }
            }
        }
        .frame(maxWidth: 480)
    }

    private func wide(_ title: String, image: String? = nil, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack {
                if let image { Image(systemName: image).accessibilityHidden(true) }
                Text(title).fontWeight(.semibold)
            }
            .frame(maxWidth: .infinity)
        }
        .buttonStyle(.bordered)
        .controlSize(.large)
    }

    private func subjects(_ subjects: [String]) -> some View {
        ScrollView(.horizontal) {
            HStack {
                ForEach(subjects, id: \.self) { subject in
                    Text(subject)
                        .font(.footnote)
                        .foregroundStyle(Color(argb: palette.softInk))
                        .padding(.horizontal, 10)
                        .padding(.vertical, 4)
                        .background(Color(argb: palette.soft), in: .capsule)
                }
            }
        }
        .scrollIndicators(.hidden)
        .scrollBounceBehavior(.basedOnSize, axes: .horizontal)
        .fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder private func shops(_ shops: [Shop]) -> some View {
        if !shops.isEmpty {
            VStack(alignment: .leading, spacing: 0) {
                Text("Find it")
                    .font(.headline)
                    .foregroundStyle(Color(argb: palette.ink))
                    .accessibilityAddTraits(.isHeader)
                    .padding(.bottom, 6)
                ForEach(shops, id: \.url) { shop in
                    if let url = URL(string: shop.url) {
                        Link(destination: url) {
                            HStack {
                                Text(shop.label)
                                Spacer()
                                Image(systemName: "arrow.up.right").font(.footnote)
                            }
                            .padding(.vertical, 12)
                        }
                        Divider()
                    }
                }
            }
            .frame(maxWidth: 640)
        }
    }

    private func mark(_ tip: Tip, _ wish: Wish?) {
        change { try await model.catalog.discover.mark(tip: tip, wish: wish) }
    }

    private func change(_ action: @escaping @MainActor () async throws -> Problem?) {
        Task { fails = (try? await action()) != nil }
    }
}
