import Shared
import SwiftUI

struct PagesView: View {
    private enum Page {
        case library, discover, stats, devices
    }

    @EnvironmentObject private var model: Model
    @State private var page = Page.library
    @State private var opened: [Int64] = []
    @State private var signsIn = false
    @State private var listens = false

    var body: some View {
        TabView(selection: $page) {
            Tab("Library", systemImage: "books.vertical", value: Page.library) {
                withPlayer(LibraryView(opened: $opened, onBrowse: browse, onSignIn: signIn))
            }
            Tab("Discover", systemImage: "safari", value: Page.discover) {
                withPlayer(DiscoverView(onBrowse: browse, onSignIn: signIn))
            }
            Tab("Statistics", systemImage: "chart.bar", value: Page.stats) {
                withPlayer(StatsView(onBrowse: browse, onSignIn: signIn))
            }
            Tab("Devices", systemImage: "ipad", value: Page.devices) {
                withPlayer(DevicesView(onSignIn: signIn))
            }
        }
        .sheet(isPresented: $signsIn) { SignInView { signsIn = false } }
        .sheet(isPresented: $listens) { PlayerView() }
    }

    private func withPlayer(_ page: some View) -> some View {
        page.safeAreaInset(edge: .bottom, spacing: 0) { MiniPlayer { listens = true } }
    }

    private func browse(_ pick: Pick) {
        model.browse(pick)
        opened = []
        page = .library
    }

    private func signIn() {
        signsIn = true
    }
}

extension View {
    func opensBooks(_ onBrowse: @escaping (Pick) -> Void) -> some View {
        navigationDestination(for: Int64.self) { BookView(id: $0, onBrowse: onBrowse) }
    }
}
