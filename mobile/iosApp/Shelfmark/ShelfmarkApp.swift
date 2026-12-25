import SwiftUI

@main
struct ShelfmarkApp: App {
    @Environment(\.scenePhase) private var phase
    @StateObject private var model = Model()

    var body: some Scene {
        WindowGroup {
            RootView().environmentObject(model)
        }
        .onChange(of: phase, initial: true) { _, phase in
            if phase == .active { Task { await model.refresh() } }
        }
    }
}

private struct RootView: View {
    @EnvironmentObject private var model: Model
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Group {
            if model.account == nil {
                SignInView()
            } else {
                LibraryView()
            }
        }
        .tint(Color(argb: scheme.palette.accent))
    }
}
