import Combine
import Shared
import UIKit

@MainActor
protocol ReaderPages: ObservableObject, ReaderEngine {
    var controller: UIViewController { get }
    var onMiddleTap: () -> Void { get set }
    func search(_ text: String) -> AsyncStream<[Found]>
    func show(_ found: Found)
    func clearFound()
}

struct Found {
    let chapter: String?
    let before: String
    let text: String
    let after: String
    let progress: Double
    let spot: Any
}

extension ReadiumEngine: ReaderPages {
    var controller: UIViewController { navigator }
}

extension RustEngine: ReaderPages {}
