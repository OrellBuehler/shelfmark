import Shared
import SwiftUI

extension Color {
    init(argb: Int64) {
        self.init(
            red: Double((argb >> 16) & 0xFF) / 255,
            green: Double((argb >> 8) & 0xFF) / 255,
            blue: Double(argb & 0xFF) / 255
        )
    }
}

extension UIColor {
    convenience init(argb: Int64) { self.init(Color(argb: argb)) }
}

private struct ThemeKey: EnvironmentKey {
    static let defaultValue = Theme.spruce
}

extension EnvironmentValues {
    var theme: Theme {
        get { self[ThemeKey.self] }
        set { self[ThemeKey.self] = newValue }
    }

    var palette: Palette { colorScheme == .dark ? theme.dark : theme.light }
}

#if os(iOS)
    extension Brightness {
        var style: UIUserInterfaceStyle {
            switch self {
            case .phone: .unspecified
            case .light: .light
            case .dark: .dark
            }
        }
    }
#endif
