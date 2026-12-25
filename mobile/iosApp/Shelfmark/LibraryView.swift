import Shared
import SwiftUI

private enum Page: Hashable {
    case stats
}

struct LibraryView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @State private var path = NavigationPath()
    @State private var search = ""
    @State private var browses = false
    @State private var showsAccount = false
    @State private var signsIn = false

    var body: some View {
        let palette = scheme.palette
        NavigationStack(path: $path) {
            ScrollView {
                VStack(spacing: 16) {
                    ConnectionNotice { signsIn = true }
                    if let pick = model.filter.pick {
                        Button { browse(nil) } label: {
                            Label(pick.name, systemImage: "xmark").lineLimit(1)
                        }
                        .buttonStyle(.bordered)
                        .buttonBorderShape(.capsule)
                        .accessibilityHint("Show all books")
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 14, alignment: .top)], spacing: 20) {
                        ForEach(model.books ?? [], id: \.id) { entry in
                            NavigationLink(value: entry.id) { BookCell(entry: entry, progress: model.progress(of: entry.id)) }
                                .buttonStyle(.plain)
                        }
                    }
                }
                .padding(.horizontal)
                .padding(.bottom)
            }
            .overlay {
                if model.books == nil, model.problem == nil {
                    Loading()
                } else if model.books?.isEmpty == true {
                    Text(search.isEmpty && !model.filter.downloaded && model.filter.pick == nil ? "Your library is empty." : "No books found.")
                        .foregroundStyle(Color(argb: palette.muted))
                }
            }
            .background(Color(argb: palette.background))
            .refreshable { await model.refresh() }
            .navigationTitle("Library")
            .searchable(
                text: $search,
                placement: .navigationBarDrawer(displayMode: .always),
                prompt: prompt
            )
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .onChange(of: search) { _, search in model.show(search: search) }
            .toolbar {
                Button("Browse", systemImage: "books.vertical") { browses = true }
                Menu("Sort and filter", systemImage: "line.3.horizontal.decrease") {
                    if model.filter.pick?.kind != .series {
                        Picker("Sort by", selection: Binding(get: { model.filter.order }, set: { model.show(order: $0) })) {
                            Text("Date added").tag(Order.added)
                            Text("Title").tag(Order.title)
                            Text("Author").tag(Order.author)
                            Text("Series").tag(Order.series)
                        }
                    }
                    Toggle("Downloaded", isOn: Binding(get: { model.filter.downloaded }, set: { model.show(downloaded: $0) }))
                }
                Button("Statistics", systemImage: "chart.bar") { path.append(Page.stats) }
                Button("Account", systemImage: "person.crop.circle") { showsAccount = true }
            }
            .navigationDestination(for: Int64.self) { id in
                BookView(id: id) { pick in
                    browse(pick)
                    path = NavigationPath()
                }
            }
            .navigationDestination(for: Page.self) { _ in StatsView { signsIn = true } }
        }
        .sheet(isPresented: $browses) { BrowseView { browse($0) } }
        .sheet(isPresented: $signsIn) { SignInView { signsIn = false } }
        .alert(model.account?.name ?? "", isPresented: $showsAccount) {
            Button("Sign out", role: .destructive) { Task { try? await model.catalog.signOut() } }
            Button("Close", role: .cancel) {}
        } message: {
            Text("\(model.account?.address ?? "")\nDownloaded books are removed from this phone when you sign out.")
        }
    }

    private func browse(_ pick: Pick?) {
        search = ""
        model.catalog.browse(pick: pick)
    }

    private var prompt: String {
        switch model.books?.count ?? 0 {
        case 0: "Search"
        case 1: "Search 1 book"
        case let count: "Search \(count) books"
        }
    }
}

struct ConnectionNotice: View {
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let signedOut = model.account?.signedIn == false
        if signedOut || model.problem != nil {
            HStack {
                Text(signedOut
                    ? "Your sign-in has ended."
                    : model.problem == .unreachable
                    ? "No connection to your server. Downloaded books still open."
                    : "The server reported an error.")
                    .font(.subheadline)
                    .frame(maxWidth: .infinity, alignment: .leading)
                if signedOut { Button("Sign in", action: onSignIn).fontWeight(.semibold) }
            }
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .foregroundStyle(Color(argb: scheme.palette.softInk))
            .background(Color(argb: scheme.palette.soft), in: .rect(cornerRadius: 12))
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

private struct BookCell: View {
    let entry: Entry
    let progress: Double?
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let palette = scheme.palette
        VStack(alignment: .leading, spacing: 2) {
            CoverView(entry: entry)
                .overlay(alignment: .bottomTrailing) { badge.padding(6) }
                .padding(.bottom, 4)
            Text(entry.title)
                .font(.subheadline.weight(.semibold))
                .foregroundStyle(Color(argb: palette.ink))
            Text(entry.byline)
                .font(.caption)
                .foregroundStyle(Color(argb: palette.muted))
        }
        .lineLimit(1)
        .contentShape(.rect)
    }

    @ViewBuilder private var badge: some View {
        if progress != nil || entry.file != nil {
            ZStack {
                if let progress {
                    Circle()
                        .trim(from: 0, to: max(progress, 0.05))
                        .stroke(Color(argb: scheme.palette.onAccent), lineWidth: 2)
                        .rotationEffect(.degrees(-90))
                        .padding(5)
                } else {
                    Image(systemName: "checkmark")
                        .font(.caption2.bold())
                        .foregroundStyle(Color(argb: scheme.palette.onAccent))
                        .accessibilityLabel("Downloaded")
                }
            }
            .frame(width: 24, height: 24)
            .background(Color(argb: scheme.palette.accent), in: .circle)
        }
    }
}
