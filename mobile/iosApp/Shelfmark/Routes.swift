import Shared
import SwiftUI

enum Route: Hashable {
    case book(Int64)
    case shelf(Pick)
    case browse(Kind)
    case highlights
    case inside(String)
    case watch
}

extension View {
    func followsRoutes() -> some View {
        navigationDestination(for: Route.self) { route in
            switch route {
            case let .book(id): BookView(id: id)
            case let .shelf(pick): ShelfView(pick: pick)
            case let .browse(kind): BrowseView(kind: kind)
            case .highlights: HighlightsView()
            case let .inside(text): InsideView(text: text)
            case .watch: WatchView()
            }
        }
    }
}
