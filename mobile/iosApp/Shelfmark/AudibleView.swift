import Shared
import SwiftUI
import WebKit

struct AudibleView: View {
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var server: ServerModel
    @State private var market: Market?
    @State private var removes: AudibleAccount?
    @State private var disconnects: Fact?
    @State private var problem: String?

    var body: some View {
        let audible = model.catalog.audible
        SettingsList(title: "Audible", isReady: server.status != nil) {
            try await audible.load()
        } content: {
            if let status = server.status {
                if status.isConnected { connected(status) } else { intro }
            }
        }
        .sheet(isPresented: Binding(
            get: { server.signInPage != nil },
            set: { if !$0 { Task { try? await audible.cancelSignIn() } } }
        )) {
            if let page = server.signInPage {
                AudibleSignInView(page: page) { address in change { try await $0.finish(address: address) } }
            }
        }
        .asks($removes, "Remove", \.removal) { account in change { try await $0.remove(account: account) } }
        .asks($disconnects, "Disconnect", { $0 }) { _ in change { try await $0.disconnect() } }
        .tells($problem)
    }

    private var intro: some View {
        Section {
            Text("Sign in with your Amazon account. Then Shelfmark lists your Audible library and can add the audiobooks you own.")
            signIn
        }
    }

    @ViewBuilder private var signIn: some View {
        let audible = model.catalog.audible
        let chosen = market ?? audible.market
        Picker("Marketplace", selection: Binding(get: { chosen }, set: { market = $0 })) {
            ForEach(Market.allCases, id: \.self) { Text("\($0.label) (\($0.site))").tag($0) }
        }
        Button("Sign in") { change { try await $0.signIn(market: chosen) } }
    }

    @ViewBuilder private func connected(_ status: AudibleStatus) -> some View {
        let audible = model.catalog.audible
        let idle = server.syncing.stage == nil
        if let error = status.error { Text(error).foregroundStyle(.red) }
        Section {
            DoingRow(doing: server.syncing) { audible.syncing.stop() }
            if idle { Button("Sync now") { audible.sync() }.disabled(status.error != nil) }
            if !server.purchases.isEmpty {
                NavigationLink("Add audiobooks (\(server.purchases.count))") { TitlesView() }
            }
        } header: {
            Text(status.facts).textCase(nil)
        } footer: {
            Text(status.synced.map { "Last synced \(ago($0.int64Value))" } ?? "Not synced yet")
        }
        if let target = server.target { DownloadFolder(target: target) { folder in change { try await $0.choose(folder: folder) } } }
        Section {
            ForEach(status.accounts, id: \.key) { account in
                HStack {
                    VStack(alignment: .leading, spacing: 2) {
                        Text(account.name).lineLimit(1)
                        Small(account.facts)
                        if let problem = account.problem { Text(problem).font(.footnote).foregroundStyle(.red) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    Button("Remove") { removes = account }.buttonStyle(.borderless).disabled(!idle)
                }
            }
        } header: {
            Text("Accounts")
        }
        Section {
            signIn
        } header: {
            Text("Add another account, or sign in again if one stopped working.").textCase(nil)
        }
        Section {
            Button("Disconnect", role: .destructive) { disconnects = status.disconnecting }.disabled(!idle)
        }
    }

    private func change(_ action: @escaping @MainActor (Audible) async throws -> String?) {
        Task { problem = try? await action(model.catalog.audible) }
    }
}

private struct DownloadFolder: View {
    let target: AudibleFolders
    let onChoose: (AudibleFolder) -> Void
    @EnvironmentObject private var model: Model

    var body: some View {
        let isAdmin = model.account?.isAdmin == true
        let problem = target.problem(isAdmin: isAdmin)
        Section {
            if isAdmin, target.choices.count > 1 {
                Picker("Folder", selection: Binding(get: { target.chosen?.rootId }, set: { id in
                    if let folder = target.choices.first(where: { $0.rootId == id }) { onChoose(folder) }
                })) {
                    if target.chosen == nil { Text("None").tag(Int64?.none) }
                    ForEach(target.choices, id: \.rootId) { Text($0.label).tag(Int64?.some($0.rootId)) }
                }
            }
            if let chosen = target.chosen { Small(chosen.path) }
            if let problem {
                Text(problem)
                if isAdmin { NavigationLink("Audiobook folders") { AudioFoldersView() } }
            }
        } header: {
            Text("Folder for new audiobooks")
        }
    }
}

private struct TitlesView: View {
    @EnvironmentObject private var model: Model
    @EnvironmentObject private var server: ServerModel
    @State private var search = ""

    var body: some View {
        let audible = model.catalog.audible
        let problem = server.target?.problem(isAdmin: model.account?.isAdmin == true)
        let shown = IndexKt.matching(server.purchases, search: search)
        SettingsList(title: "Add audiobooks") {
            if problem != nil || server.adding.stage != nil || server.adding.outcome != nil {
                Section {
                    if let problem { Text(problem).foregroundStyle(.red) }
                    DoingRow(doing: server.adding) { audible.stopAdding() }
                }
            }
            Section {
                ForEach(shown, id: \.id) { row($0, isEnabled: problem == nil) }
                if shown.isEmpty { Text(search.isEmpty ? "All your audiobooks are in the library." : "Nothing found.") }
            }
        }
        .searchable(text: $search, placement: .navigationBarDrawer(displayMode: .always))
        .autocorrectionDisabled()
    }

    private func row(_ title: Entry, isEnabled: Bool) -> some View {
        let id = title.audiobookId?.int64Value ?? 0
        let waits = server.waiting.contains(id)
        return HStack(spacing: 12) {
            CoverView(entry: title, titled: false).frame(width: 52)
            VStack(alignment: .leading, spacing: 2) {
                Text(title.title).lineLimit(2)
                Small(title.byline)
                if !waits, let problem = server.failed[KotlinLong(value: id)] {
                    Text(problem).font(.footnote).foregroundStyle(.red)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            if waits {
                Small("Adding…")
            } else {
                Button("Add") { model.catalog.audible.add(titles: [title]) }.buttonStyle(.borderless).disabled(!isEnabled)
            }
        }
    }
}

private struct AudibleSignInView: View {
    let page: SignIn
    let onDone: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.colorScheme) private var scheme
    @State private var site = ""

    var body: some View {
        NavigationStack {
            SignInPage(page: page, site: $site, onDone: onDone)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(site.isEmpty ? URL(string: page.url)?.host() ?? "" : site)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                }
        }
        .tint(Color(argb: scheme.palette.accent))
        .interactiveDismissDisabled()
    }
}

private struct SignInPage: UIViewRepresentable {
    let page: SignIn
    @Binding var site: String
    let onDone: (String) -> Void

    func makeCoordinator() -> Coordinator { Coordinator(self) }

    func makeUIView(context: Context) -> WKWebView {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = .nonPersistent()
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.navigationDelegate = context.coordinator
        if let url = URL(string: page.url) { view.load(URLRequest(url: url)) }
        return view
    }

    func updateUIView(_: WKWebView, context _: Context) {}

    final class Coordinator: NSObject, WKNavigationDelegate {
        private let parent: SignInPage
        private var isOver = false

        init(_ parent: SignInPage) { self.parent = parent }

        func webView(_: WKWebView, decidePolicyFor action: WKNavigationAction) async -> WKNavigationActionPolicy {
            guard let address = action.request.url?.absoluteString, action.targetFrame?.isMainFrame == true,
                  parent.page.isDone(address: address) else { return .allow }
            if !isOver { parent.onDone(address) }
            isOver = true
            return .cancel
        }

        func webView(_ view: WKWebView, didCommit _: WKNavigation!) {
            parent.site = view.url?.host() ?? ""
        }
    }
}
