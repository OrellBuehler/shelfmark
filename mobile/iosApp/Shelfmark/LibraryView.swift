import Shared
import SwiftUI

struct LibraryView: View {
    @Binding var opened: [Int64]
    let onBrowse: (Pick) -> Void
    let onSignIn: () -> Void
    let onImports: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme
    @State private var browses = false
    @State private var showsAccount = false
    @State private var adds = false

    var body: some View {
        let palette = scheme.palette
        NavigationStack(path: $opened) {
            ScrollView {
                VStack(spacing: 16) {
                    ConnectionNotice(problem: model.problem, onSignIn: onSignIn)
                    if !model.imports.isEmpty { Button(ImportsKt.summary(imports: model.imports), action: onImports) }
                    if let pick = model.filter.pick {
                        Button { model.browse(nil) } label: {
                            Label(pick.name, systemImage: "xmark").lineLimit(1)
                        }
                        .buttonStyle(.bordered)
                        .buttonBorderShape(.capsule)
                        .accessibilityHint("Show all books")
                        .frame(maxWidth: .infinity, alignment: .leading)
                    }
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 14, alignment: .top)], spacing: 20) {
                        ForEach(model.books ?? [], id: \.id) { entry in
                            NavigationLink(value: entry.id) { BookCell(entry: entry, progress: model.progress(of: entry.id) ?? model.progress(of: entry.audioKey)) }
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
                    Text(model.search.isEmpty && !model.filter.downloaded && !model.filter.audio && model.filter.pick == nil ? "Your library is empty." : "No books found.")
                        .foregroundStyle(Color(argb: palette.muted))
                }
            }
            .background(Color(argb: palette.background))
            .refreshable { await model.refresh() }
            .navigationTitle("Library")
            .searchable(
                text: $model.search,
                placement: .navigationBarDrawer(displayMode: .always),
                prompt: prompt
            )
            .autocorrectionDisabled()
            .textInputAutocapitalization(.never)
            .onChange(of: model.search) { _, search in model.show(search: search) }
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
                    if model.hasAudio {
                        Toggle("Audiobooks", isOn: Binding(get: { model.filter.audio }, set: { model.show(audio: $0) }))
                    }
                }
                if model.account?.isAdmin == true { Button("Add books", systemImage: "plus") { adds = true } }
                Button("Account", systemImage: "person.crop.circle") { showsAccount = true }
            }
            .opensBooks(onBrowse)
        }
        .fileImporter(isPresented: $adds, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            if case let .success(files) = result, !files.isEmpty { model.add(files) }
        }
        .sheet(isPresented: $browses) { BrowseView(onPick: onBrowse) }
        .alert(model.account?.name ?? "", isPresented: $showsAccount) {
            Button("Sign out", role: .destructive) { Task { try? await model.catalog.signOut() } }
            Button("Close", role: .cancel) {}
        } message: {
            Text("\(model.account?.address ?? "")\nDownloaded books are removed from this phone when you sign out.")
        }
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
    let problem: Problem?
    let onSignIn: () -> Void
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let signedOut = model.account?.signedIn == false
        if signedOut || problem != nil {
            HStack {
                Text(signedOut
                    ? "Your sign-in has ended."
                    : problem == .unreachable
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
                .overlay(alignment: .bottomTrailing) { badges.padding(6) }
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

    private var badges: some View {
        HStack(spacing: 4) {
            if entry.playable {
                Image(systemName: "headphones")
                    .font(.caption2.bold())
                    .foregroundStyle(.white)
                    .frame(width: 24, height: 24)
                    .background(.black.opacity(0.55), in: .circle)
                    .accessibilityLabel("Audiobook")
            }
            badge
        }
    }

    @ViewBuilder private var badge: some View {
        if progress != nil || entry.file != nil || (entry.isAudiobook && entry.audioSaved) {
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
