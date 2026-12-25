// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "ShelfmarkReader",
    platforms: [.iOS("18.0")],
    products: [
        .library(name: "ShelfmarkReader", targets: ["ShelfmarkReader"]),
    ],
    targets: [
        .binaryTarget(name: "ShelfmarkReaderFFI", path: "build/ShelfmarkReaderFFI.xcframework"),
        .target(
            name: "ShelfmarkReader",
            dependencies: ["ShelfmarkReaderFFI"],
            path: "Sources",
            linkerSettings: [
                .linkedFramework("CoreFoundation"),
                .linkedFramework("CoreGraphics"),
                .linkedFramework("CoreText"),
            ]
        ),
        .testTarget(
            name: "ShelfmarkReaderTests",
            dependencies: ["ShelfmarkReader"],
            path: "Tests",
            resources: ["sample", "aloud", "lighthouse"].map { .copy("Resources/\($0).epub") }
        ),
    ]
)
