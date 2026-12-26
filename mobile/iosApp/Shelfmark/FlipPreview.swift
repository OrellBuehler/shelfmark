import Shared
import SwiftUI

private let ahead = 6
private let widest: CGFloat = 0.68

struct Leaf: Identifiable {
    let id: String
    let place: Place
    let beside: @MainActor (Bool) async -> Leaf?
    let picture: @MainActor (CGSize) async -> UIImage?
}

typealias Leaves = @MainActor (Double?) async -> Leaf?

@MainActor
final class Flip: ObservableObject {
    @Published private(set) var isOpen = false
    @Published private(set) var row: [Leaf] = []
    @Published private(set) var home: Leaf?
    @Published var at: String? { didSet { if at != oldValue { fill() } } }
    var isStill = true { didSet { fill() } }
    private var leaves: Leaves?
    private var wish: Double??
    private var isWhole = (before: false, after: false)
    private var work: Task<Void, Never>?

    var current: Leaf? { row.first { $0.id == at } }

    func open(_ leaves: @escaping Leaves) {
        guard !isOpen else { return }
        (row, home, at, isStill, isOpen) = ([], nil, nil, true, true)
        self.leaves = leaves
        look(at: nil)
    }

    func close() {
        guard isOpen else { return }
        isOpen = false
        leaves = nil
    }

    func look(at progress: Double?) {
        wish = .some(progress)
        fill()
    }

    private func fill() {
        guard work == nil else { return }
        work = Task {
            while await step() {}
            work = nil
        }
    }

    private func step() async -> Bool {
        guard let leaves else { return false }
        if let progress = wish {
            wish = nil
            guard let leaf = await leaves(progress) else { return wish != nil }
            guard wish == nil else { return true }
            isWhole = (false, false)
            row = [leaf]
            at = leaf.id
            if progress == nil { home = leaf }
            return true
        }
        guard let index = row.firstIndex(where: { $0.id == at }), let first = row.first, let last = row.last else { return false }
        if !isWhole.after, row.count - index <= ahead {
            let next = await last.beside(true)
            guard wish == nil else { return true }
            if let next { row.append(next) } else { isWhole.after = true }
            return true
        }
        guard !isWhole.before, index < ahead, isStill else { return false }
        let next = await first.beside(false)
        guard wish == nil, isStill else { return true }
        if let next { row.insert(next, at: 0) } else { isWhole.before = true }
        return true
    }
}

struct FlipPreview: View {
    @ObservedObject var flip: Flip
    let look: Look
    let isRightToLeft: Bool
    let label: (Place) -> String
    let back: (Place) -> String
    let onOpen: (Leaf) -> Void
    let onBack: () -> Void

    var body: some View {
        GeometryReader { space in
            let window = UIScreen.main.bounds.size
            let ratio = window.width / window.height
            let height = max(min(space.size.height - 96, space.size.width * widest / ratio), 48)
            let size = CGSize(width: height * ratio, height: height)
            ScrollView(.horizontal) {
                LazyHStack(spacing: 16) {
                    ForEach(flip.row) { leaf in
                        LeafPicture(leaf: leaf, size: size, look: look, isHome: leaf.id == flip.home?.id) { onOpen(leaf) }
                            .accessibilityLabel(label(leaf.place))
                    }
                }
                .scrollTargetLayout()
                .frame(height: space.size.height)
            }
            .contentMargins(.horizontal, (space.size.width - size.width) / 2, for: .scrollContent)
            .scrollTargetBehavior(.viewAligned)
            .scrollPosition(id: $flip.at, anchor: .center)
            .scrollIndicators(.hidden)
            .onScrollPhaseChange { _, phase in flip.isStill = phase == .idle }
            .environment(\.layoutDirection, isRightToLeft ? .rightToLeft : .leftToRight)
            .overlay(alignment: .bottom) {
                if let home = flip.home, let current = flip.current, current.id != home.id {
                    Button(back(home.place), action: onBack)
                        .buttonStyle(.bordered)
                        .buttonBorderShape(.capsule)
                        .padding(.bottom, 6)
                }
            }
        }
    }
}

private struct LeafPicture: View {
    let leaf: Leaf
    let size: CGSize
    let look: Look
    let isHome: Bool
    let onOpen: () -> Void
    @State private var picture: UIImage?

    var body: some View {
        Button(action: onOpen) {
            ZStack {
                if let picture {
                    Image(uiImage: picture).resizable().scaledToFit()
                } else {
                    Color(argb: look.paper.background)
                }
            }
            .clipShape(.rect(cornerRadius: 8))
            .overlay {
                RoundedRectangle(cornerRadius: 8)
                    .stroke(isHome ? AnyShapeStyle(.tint) : AnyShapeStyle(.separator), lineWidth: isHome ? 2 : 1)
            }
            .shadow(color: .black.opacity(0.15), radius: 6)
            .frame(width: size.width, height: size.height)
        }
        .buttonStyle(.plain)
        .task(id: size) { picture = await leaf.picture(size) }
    }
}
