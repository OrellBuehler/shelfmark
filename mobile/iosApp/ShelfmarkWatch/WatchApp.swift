import Shared
import SwiftUI

@main
struct WatchApp: App {
    @Environment(\.scenePhase) private var phase
    @StateObject private var model = WatchModel()

    var body: some Scene {
        WindowGroup {
            RootView().environmentObject(model).environmentObject(model.speaker)
        }
        .onChange(of: phase, initial: true) { _, phase in
            if phase == .active { Task { await model.wake() } }
            if phase == .background { model.sendLater() }
        }
        .backgroundTask(.watchConnectivity) { await model.receive() }
        .backgroundTask(.urlSession(WatchKt.DOWNLOADS)) { await model.settleDownloads() }
        .backgroundTask(.appRefresh) { _ in await model.send() }
    }
}

private struct RootView: View {
    @EnvironmentObject private var model: WatchModel

    var body: some View {
        let theme = model.appearance.theme
        Group {
            if model.account == nil {
                WelcomeView()
            } else {
                BooksView()
            }
        }
        .environment(\.theme, theme)
    }
}

private struct WelcomeView: View {
    var body: some View {
        ScrollView {
            VStack(spacing: 8) {
                Image("Bookmark")
                    .resizable()
                    .frame(width: 44, height: 44)
                    .clipShape(.rect(cornerRadius: 10))
                    .accessibilityHidden(true)
                Text("Shelfmark").font(.headline)
                Text("Open Shelfmark on your iPhone and sign in there. Your audiobooks then show up here.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
            }
            .padding(.horizontal)
        }
    }
}
