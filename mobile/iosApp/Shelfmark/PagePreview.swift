import Shared
import ShelfmarkReader
import SwiftUI

private let part: CGFloat = 2

struct PagePreview: View {
    let path: String
    let look: Look
    let progress: Double?
    let sheets: SheetEngine?
    @StateObject private var painter = Painter()

    var body: some View {
        ZStack {
            if let picture = painter.picture {
                Image(uiImage: picture)
                    .resizable()
                    .scaledToFit()
                    .frame(width: UIScreen.main.bounds.width / 3)
                    .frame(maxHeight: UIScreen.main.bounds.height / 3)
                    .clipShape(.rect(cornerRadius: 8))
                    .overlay { RoundedRectangle(cornerRadius: 8).stroke(.separator) }
                    .shadow(radius: 8)
                    .padding(.bottom, 16)
                    .accessibilityHidden(true)
            }
        }
        .onChange(of: progress, initial: true) { _, progress in painter.show(progress, path: path, look: look, sheets: sheets) }
    }
}

@MainActor
private final class Painter: ObservableObject {
    @Published private(set) var picture: UIImage?
    private var reader: EpubReader?
    private var wanted: Double?
    private var paints = false

    func show(_ progress: Double?, path: String, look: Look, sheets: SheetEngine?) {
        wanted = progress
        guard progress != nil else {
            picture = nil
            reader = nil
            return
        }
        guard !paints else { return }
        paints = true
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        let style = look.style(edges: window?.safeAreaInsets ?? .zero, scroll: false)
        let (size, scale) = (UIScreen.main.bounds.size, UIScreen.main.scale / part)
        let screen = Screen(width: UInt32(size.width * scale), height: UInt32(size.height * scale), density: Float(scale))
        Task {
            var painted: Double?
            while let next = wanted, next != painted {
                let found: UIImage?
                if let sheets {
                    let window = CGSize(width: size.width / 3, height: size.height / 3)
                    found = await sheets.preview(at: next, in: window, paper: look.paper)
                } else {
                    let opened = reader
                    let (book, page) = await Task.detached {
                        let book = try? opened ?? EpubReader.open(path: path, screen: screen, style: style)
                        return (book, book?.picture(at: next, width: Int(screen.width)))
                    }.value
                    if wanted != nil { reader = book }
                    found = page
                }
                painted = next
                guard wanted != nil else { break }
                picture = found
            }
            paints = false
        }
    }
}

extension EpubReader {
    func picture(at progress: Double, width: Int) -> UIImage? {
        guard
            let page = try? openLocator(locator: Locator(href: nil, totalProgress: progress)),
            let pixels = try? render(page: page, marks: [])
        else { return nil }
        return UIImage(pixels: pixels, width: width)
    }
}

extension UIImage {
    convenience init?(pixels: Data, width: Int, scale: CGFloat = 1) {
        guard
            let provider = CGDataProvider(data: pixels as CFData),
            let picture = CGImage(
                width: width,
                height: pixels.count / 4 / width,
                bitsPerComponent: 8,
                bitsPerPixel: 32,
                bytesPerRow: width * 4,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipLast.rawValue),
                provider: provider,
                decode: nil,
                shouldInterpolate: true,
                intent: .defaultIntent
            )
        else { return nil }
        self.init(cgImage: picture, scale: scale, orientation: .up)
    }
}
