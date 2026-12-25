import Combine
import Shared
import UIKit

@MainActor
protocol ReaderPages: ObservableObject, ReaderEngine {
    var controller: UIViewController { get }
    var onMiddleTap: () -> Void { get set }
}

extension ReadiumEngine: ReaderPages {
    var controller: UIViewController { navigator }
}

extension RustEngine: ReaderPages {}
