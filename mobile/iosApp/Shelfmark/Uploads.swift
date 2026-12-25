import Foundation
import Shared
import UIKit

private let largest = 1600.0

@MainActor
func upload(_ file: URL) async -> Upload {
    let copy = newUpload()
    await Task.detached {
        let opened = file.startAccessingSecurityScopedResource()
        defer { if opened { file.stopAccessingSecurityScopedResource() } }
        NSFileCoordinator().coordinate(readingItemAt: file, options: .withoutChanges, error: nil) { found in
            try? FileManager.default.copyItem(at: found, to: copy)
        }
    }.value
    return Upload(name: file.lastPathComponent, path: copy.path)
}

func savedPicture(_ data: Data) -> String? {
    guard let picture = UIImage(data: data) else { return nil }
    let scale = min(1, largest / max(picture.size.width, picture.size.height))
    let size = CGSize(width: picture.size.width * scale, height: picture.size.height * scale)
    let file = newUpload()
    guard
        let jpeg = picture.preparingThumbnail(of: size)?.jpegData(compressionQuality: 0.9),
        (try? jpeg.write(to: file)) != nil
    else { return nil }
    return file.path
}

private func newUpload() -> URL {
    URL.temporaryDirectory.appending(path: UUID().uuidString)
}
