import SwiftUI

@main
struct ShelfmarkApp: App {
    @Environment(\.scenePhase) private var phase
    @StateObject private var model = Model.shared

    var body: some Scene {
        WindowGroup {
            RootView().environmentObject(model).environmentObject(model.speaker).environmentObject(model.server)
        }
        .onChange(of: phase, initial: true) { _, phase in
            if phase == .active { Task { await model.refresh() } }
            if phase == .background {
                model.planFreshening()
                Task {
                    await model.showGlimpse()
                    await model.schedule()
                }
            }
        }
        .backgroundTask(.appRefresh(freshening)) { await model.freshen() }
    }
}

private struct RootView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let theme = model.appearance.theme
        Group {
            if model.account == nil {
                SignInView()
            } else {
                PagesView()
            }
        }
        .tint(Color(argb: (scheme == .dark ? theme.dark : theme.light).accent))
        .environment(\.theme, theme)
        .task(id: model.appearance.brightness) {
            let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            scenes.flatMap(\.windows).forEach { $0.overrideUserInterfaceStyle = model.appearance.brightness.style }
        }
    }
}
