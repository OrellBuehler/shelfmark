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

    var body: some View {
        TabView(selection: $page) {
            Tab("Library", systemImage: "books.vertical", value: Page.library) {
                LibraryView(opened: $opened, onBrowse: browse, onSignIn: signIn)
            }
            Tab("Discover", systemImage: "safari", value: Page.discover) {
                DiscoverView(onBrowse: browse, onSignIn: signIn)
            }
            Tab("Statistics", systemImage: "chart.bar", value: Page.stats) {
                StatsView(onBrowse: browse, onSignIn: signIn)
            }
            Tab("Devices", systemImage: "ipad", value: Page.devices) {
                DevicesView(onSignIn: signIn)
            }
        }
        .sheet(isPresented: $signsIn) { SignInView { signsIn = false } }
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
