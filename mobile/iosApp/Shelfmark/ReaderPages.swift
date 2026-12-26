import Combine
import Shared
import UIKit

@MainActor
protocol ReaderPages: ObservableObject, ReaderEngine {
    var controller: UIViewController { get }
    var onMiddleTap: () -> Void { get set }
    var onPull: () -> Void { get set }
    var onJump: () -> Void { get set }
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
    var isRightToLeft: Bool { get }
    func isFixed() -> Bool
    var showsNote: Bool { get }
    func leaves() -> Leaves
}

extension ReaderPages {
    var sheets: SheetEngine? { nil }
    var aloud: ReadAloud? { nil }
    var isRightToLeft: Bool { false }
    func isFixed() -> Bool { true }
    var showsNote: Bool { false }
}

struct Found {
    let chapter: String?
    let before: String
    let text: String
    let after: String
    let progress: Double
    let spot: Any
}

extension RustEngine: ReaderPages {}

extension SheetEngine: ReaderPages {}
