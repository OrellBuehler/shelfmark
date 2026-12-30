import Shared
import SwiftUI

struct PagesView: View {
    private enum Page {
        case home, library, discover, stats, devices
    }

    @EnvironmentObject private var model: Model
    @State private var page = Page.home
    @State private var opened: [Route] = []
    @State private var signsIn = false
    @State private var listens = false
    @State private var adds = false

    var body: some View {
        TabView(selection: $page) {
            Tab("Home", systemImage: "house", value: Page.home) {
                withPlayer(HomeView(
                    opened: $opened,
                    onLane: { lane in
                        model.show(lane)
                        page = .library
                    },
                    onInsights: { page = .stats },
                    onSignIn: signIn,
                    onImports: { adds = true }
                ))
            }
            Tab("Library", systemImage: "books.vertical", value: Page.library) {
                withPlayer(LibraryView(onDiscover: discover, onSignIn: signIn))
            }
            Tab("Discover", systemImage: "safari", value: Page.discover) {
                withPlayer(DiscoverView(onSignIn: signIn))
            }
            Tab("Insights", systemImage: "chart.bar", value: Page.stats) {
                withPlayer(StatsView(onSignIn: signIn))
            }
            Tab("Devices", systemImage: "ipad", value: Page.devices) {
                withPlayer(DevicesView(onSignIn: signIn))
            }
        }
        .sheet(isPresented: $signsIn) { SignInView { signsIn = false } }
        .sheet(isPresented: $listens) { PlayerView() }
        .sheet(isPresented: $adds, onDismiss: { model.catalog.imports.clear() }) {
            ImportsView { book in
                adds = false
                opened = [.book(book)]
                page = .home
            }
        }
        .onChange(of: model.imports.count) { _, count in adds = count > 0 }
        .onOpenURL { $0.scheme == "shelfmark" ? follow($0) : model.add([$0]) }
        .alert("Only administrators of your server can add books.", isPresented: $model.refusesFiles) {}
        .alert("This book can't be opened.", isPresented: $model.cannotOpen) {}
    }

    private func withPlayer(_ page: some View) -> some View {
        page.safeAreaInset(edge: .bottom, spacing: 0) { MiniPlayer { listens = true } }
    }

    private func discover(_ search: String) {
        Task { try? await model.catalog.discover.search(text: search) }
        page = .discover
    }

    private func follow(_ link: URL) {
        guard let id = Int64(link.lastPathComponent) else {
            if !model.isReading { page = .stats }
            return
        }
        if link.host() == "listen" {
            Task {
                for await entry in model.catalog.entry(id: id) {
                    guard let entry else { continue }
                    model.catalog.player.open(entry: entry, at: nil)
                    return
                }
            }
        } else if !model.isReading {
            (signsIn, listens, adds) = (false, false, false)
            page = .home
            model.resumes = id
        }
    }

    private func signIn() {
        signsIn = true
    }
}
