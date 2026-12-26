import Shared
import SwiftUI

struct AppearanceView: View {
    @EnvironmentObject private var model: Model

    var body: some View {
        let now = model.appearance
        SettingsList(title: "Appearance") {
            Section("Theme") {
                LazyVGrid(columns: [GridItem(.flexible(), spacing: 12), GridItem(.flexible())], spacing: 12) {
                    ForEach(Theme.allCases, id: \.self) { theme in
                        ThemeCard(theme: theme, chosen: theme == now.theme) { change(theme: theme) }
                    }
                }
                .listRowInsets(EdgeInsets())
                .listRowBackground(Color.clear)
            }
            Section {
                Picker("Light or dark", selection: Binding(get: { now.brightness }, set: { change(brightness: $0) })) {
                    ForEach(Brightness.allCases, id: \.self) { Text($0.label).tag($0) }
                }
            }
            Section {
                Toggle(isOn: Binding(get: { now.shared }, set: { change(shared: $0) })) {
                    VStack(alignment: .leading, spacing: 2) {
                        Text("Use this theme on all my devices")
                        Small("Saved with your account. Turn it off to choose one for this phone only.")
                    }
                }
            }
        }
    }

    private func change(theme: Theme? = nil, brightness: Brightness? = nil, shared: Bool? = nil) {
        let now = model.appearance
        model.catalog.setAppearance(appearance: Appearance(
            theme: theme ?? now.theme,
            brightness: brightness ?? now.brightness,
            shared: shared ?? now.shared,
            waiting: false
        ))
    }
}

private struct ThemeCard: View {
    let theme: Theme
    let chosen: Bool
    let onChoose: () -> Void
    @Environment(\.palette) private var palette
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        Button(action: onChoose) {
            VStack(alignment: .leading, spacing: 0) {
                preview(scheme == .dark ? theme.dark : theme.light)
                VStack(alignment: .leading, spacing: 2) {
                    Text(theme.label).font(.subheadline.weight(.semibold))
                    Small(theme.hint)
                }
                .padding(12)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color(argb: palette.surface))
            .clipShape(.rect(cornerRadius: 16))
            .overlay {
                RoundedRectangle(cornerRadius: 16)
                    .strokeBorder(Color(argb: chosen ? palette.accent : palette.line), lineWidth: chosen ? 2 : 1)
            }
        }
        .buttonStyle(.plain)
        .accessibilityAddTraits(chosen ? .isSelected : [])
    }

    private func preview(_ palette: Palette) -> some View {
        HStack(alignment: .top, spacing: 10) {
            RoundedRectangle(cornerRadius: 5).fill(Color(argb: palette.accent)).frame(width: 34, height: 51)
            VStack(alignment: .leading, spacing: 7) {
                Capsule().fill(Color(argb: palette.ink)).frame(width: 52, height: 6)
                Capsule().fill(Color(argb: palette.muted)).frame(width: 36, height: 6)
                Capsule().fill(Color(argb: palette.soft)).frame(width: 32, height: 12)
            }
            .padding(10)
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(Color(argb: palette.surface), in: .rect(topLeadingRadius: 8, topTrailingRadius: 8))
        }
        .padding([.horizontal, .top], 14)
        .frame(height: 76)
        .background(Color(argb: palette.background))
    }
}
