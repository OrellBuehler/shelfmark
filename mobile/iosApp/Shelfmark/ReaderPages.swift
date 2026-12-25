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
    var selected: Selected? { get }
    var onMark: (String) -> Void { get set }
    func clearSelection()
    func pageEnd() async -> Place?
    func isInLastSection() -> Bool
    func draw(_ marks: [Marking]) async
    var sheets: SheetEngine? { get }
    var aloud: ReadAloud? { get }
}

extension ReaderPages {
    var sheets: SheetEngine? { nil }
    var aloud: ReadAloud? { nil }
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

extension SheetEngine: ReaderPages {}
