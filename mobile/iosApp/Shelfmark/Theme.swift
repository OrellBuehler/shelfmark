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

extension ColorScheme {
    var palette: Palette { self == .dark ? .dark : .light }
}
