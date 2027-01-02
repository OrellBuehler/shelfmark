import Shared
import SwiftUI

struct LibraryView: View {
    let onDiscover: (String) -> Void
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette

    var body: some View {
        let searches = !model.filter.search.trimmingCharacters(in: .whitespaces).isEmpty
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    ConnectionNotice(problem: model.problem, onSignIn: onSignIn)
                    if searches { suggestions } else { doors }
                    if model.hasAudio {
                        Picker("Show", selection: Binding(get: { model.filter.scope }, set: { model.show(scope: $0) })) {
                            ForEach(Scope.allCases, id: \.self) { Text($0.label).tag($0) }
                        }
                        .pickerStyle(.segmented)
                    }
                    if model.watch != .none, model.filter.scope == .audiobooks, !searches { onWatch }
                    statuses
                    if let books = model.books {
                        sorting(books.count)
                        BooksGrid(entries: books)
                        if books.isEmpty { empty(searches) }
                    }
                }
                .padding([.horizontal, .bottom])
            }
            .overlay { if model.books == nil, model.problem == nil { Loading() } }
            .background(Color(argb: palette.background))
            .refreshable { await model.refresh() }
            .navigationTitle("Library")
            .searchable(text: $model.search, placement: .navigationBarDrawer(displayMode: .always), prompt: "Search")
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .onChange(of: model.search) { _, search in model.show(search: search) }
            .toolbar { LayoutButton() }
            .followsRoutes()
        }
    }

    private var doors: some View {
        let kinds: [Kind] = [.authors, .series, .tags, .saved].filter { kind in model.choices.contains { $0.pick.kind == kind } }
        return HStack(spacing: 8) {
            ForEach(kinds, id: \.self) { kind in
                NavigationLink(value: Route.browse(kind)) {
                    VStack(spacing: 6) {
                        Image(systemName: kind.image)
                            .font(.title3)
                            .frame(height: 24)
                            .foregroundStyle(Color(argb: palette.accent))
                        Text(kind.label)
                            .font(.footnote.weight(.medium))
                            .foregroundStyle(Color(argb: palette.ink))
                    }
                    .frame(maxWidth: .infinity)
                    .padding(.vertical, 12)
                    .background(Color(argb: palette.surface), in: .rect(cornerRadius: 16))
                }
                .buttonStyle(.plain)
            }
        }
    }

    @ViewBuilder private var suggestions: some View {
        suggestion("Search inside the books", "text.magnifyingglass", .inside(model.filter.search))
        ForEach(model.catalog.suggest(search: model.filter.search), id: \.pick) { choice in
            suggestion(choice.pick.name, choice.pick.kind.image, .shelf(choice.pick), kind: choice.pick.kind.label, hint: choice.text)
        }
    }

    private func suggestion(_ text: String, _ image: String, _ route: Route, kind: String = "", hint: String? = nil) -> some View {
        NavigationLink(value: route) {
            HStack(spacing: 14) {
                Image(systemName: image)
                    .frame(width: 24)
                    .foregroundStyle(Color(argb: palette.accent))
                    .accessibilityLabel(kind)
                    .accessibilityHidden(kind.isEmpty)
                Text(text)
                    .lineLimit(1)
                    .foregroundStyle(Color(argb: palette.ink))
                    .frame(maxWidth: .infinity, alignment: .leading)
                if let hint { Muted(text: hint) }
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }

    private var onWatch: some View {
        NavigationLink(value: Route.watch) {
            HStack(spacing: 14) {
                Image(systemName: "applewatch")
                    .font(.title3)
                    .foregroundStyle(Color(argb: palette.accent))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 2) {
                    Text("Apple Watch").font(.subheadline.weight(.semibold)).foregroundStyle(Color(argb: palette.ink))
                    Muted(text: "Choose the audiobooks for listening without your iPhone")
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Image(systemName: "chevron.right")
                    .font(.footnote.weight(.semibold))
                    .foregroundStyle(Color(argb: palette.muted))
                    .accessibilityHidden(true)
            }
            .padding(14)
            .background(Color(argb: palette.surface), in: .rect(cornerRadius: 16))
        }
        .buttonStyle(.plain)
    }

    private var statuses: some View {
        ScrollView(.horizontal) {
            HStack(spacing: 8) {
                ForEach(Status.allCases, id: \.self) { status in
                    chip(status.label, model.filter.status == status) { on in model.show(status: on ? status : nil) }
                }
                chip("Downloaded", model.filter.downloaded) { on in model.show(downloaded: on) }
            }
            .padding(.horizontal)
        }
        .scrollIndicators(.hidden)
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, -16)
    }

    private func chip(_ name: String, _ on: Bool, _ change: @escaping (Bool) -> Void) -> some View {
        Button { change(!on) } label: {
            Text(name)
                .font(.subheadline)
                .foregroundStyle(Color(argb: on ? palette.onAccent : palette.ink))
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(Color(argb: on ? palette.accent : palette.surface), in: .capsule)
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(on ? .isSelected : [])
    }

    private func sorting(_ count: Int) -> some View {
        HStack {
            Muted(text: count == 1 ? "1 book" : "\(count) books")
            Spacer()
            Menu {
                Picker("Sort by", selection: Binding(get: { model.filter.order }, set: { model.show(order: $0) })) {
                    ForEach(Order.allCases, id: \.self) { Text($0.label).tag($0) }
                }
            } label: {
                Label(model.filter.order.label, systemImage: "arrow.up.arrow.down").font(.subheadline)
            }
            .accessibilityLabel("Sort by \(model.filter.order.label)")
        }
    }

    private func empty(_ searches: Bool) -> some View {
        VStack(spacing: 16) {
            Text(model.filter.narrows ? "No books found." : "Your library is empty.")
                .foregroundStyle(Color(argb: palette.muted))
            if searches { Button("Search in Discover") { onDiscover(model.filter.search) }.buttonStyle(.bordered) }
        }
        .frame(maxWidth: .infinity)
        .padding(.vertical, 40)
    }
}

extension Kind {
    var label: String {
        switch self {
        case .authors: "Authors"
        case .series: "Series"
        case .tags: "Tags"
        case .status: "Status"
        case .saved: "Saved"
        }
    }

    var image: String {
        switch self {
        case .authors: "person"
        case .series: "square.stack"
        case .tags: "tag"
        case .status: "checkmark"
        case .saved: "bookmark"
        }
    }
}

private extension Order {
    var label: String {
        switch self {
        case .added: "Date added"
        case .title: "Title"
        case .author: "Author"
        case .series: "Series"
        }
    }
}

struct ConnectionNotice: View {
    let problem: Problem?
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.palette) private var palette

    var body: some View {
        let signedOut = model.account?.signedIn == false
        if signedOut || problem != nil {
            HStack {
                Text(signedOut
                    ? "Your sign-in has ended."
                    : problem == .unreachable
                    ? "No connection to your server. Downloaded books still open."
                    : problem == .outdated
                    ? "Your server is too old for this app. Update the server."
                    : "The server reported an error.")
                    .font(.subheadline)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if signedOut { Button("Sign in", action: onSignIn).fontWeight(.semibold) }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .foregroundStyle(Color(argb: palette.softInk))
            .background(Color(argb: palette.soft), in: .rect(cornerRadius: 12))
        }
    }
}

struct Loading: View {
    @State private var shows = false

    var body: some View {
        ProgressView()
            .opacity(shows ? 1 : 0)
            .task {
                try? await Task.sleep(for: .milliseconds(500))
                shows = true
            }
    }
}
