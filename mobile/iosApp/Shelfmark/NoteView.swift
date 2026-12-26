import Shared
import ShelfmarkReader
import SwiftUI

struct DrawnNote {
    let reader: EpubReader
    let strips: [(page: Page, picture: UIImage)]

    var height: CGFloat { strips.reduce(0) { $0 + $1.picture.size.height } }

    func hit(_ index: Int, _ point: CGPoint) -> Hit? {
        let (page, picture) = strips[index]
        return try? reader.hit(page: page, x: Float(point.x * picture.scale), y: Float(point.y * picture.scale))
    }
}

extension Paper {
    var raised: Int64 {
        [16, 8, 0].reduce(0xFF) { color, shift in
            let (background, ink) = ((background >> shift) & 0xFF, (ink >> shift) & 0xFF)
            return color << 8 | (background * 23 + ink * 2) / 25
        }
    }
}

struct NoteView: View {
    static let button: CGFloat = 48
    let note: DrawnNote
    let text: String
    let look: Look
    let onHit: (Hit) -> Void
    let onPage: (() -> Void)?

    var body: some View {
        VStack(spacing: 0) {
            ScrollView {
                VStack(spacing: 0) {
                    ForEach(note.strips.indices, id: \.self) { index in
                        Image(uiImage: note.strips[index].picture)
                            .onTapGesture { point in if let hit = note.hit(index, point) { onHit(hit) } }
                    }
                }
                .frame(maxWidth: .infinity)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(text)
                .accessibilityAddTraits(.isStaticText)
            }
            .scrollBounceBehavior(.basedOnSize)
            if let onPage {
                Divider()
                Button("Go to the note", action: onPage)
                    .frame(height: Self.button)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 18)
            }
        }
        .background(Color(argb: look.paper.raised), ignoresSafeAreaEdges: .all)
        .environment(\.colorScheme, look.paper.isDark ? .dark : .light)
        .tint(Color(argb: (look.paper.isDark ? Theme.spruce.dark : Theme.spruce.light).accent))
    }
}
