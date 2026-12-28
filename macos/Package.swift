// swift-tools-version: 6.2
// The macOS app. `macos/build-core.sh` first: it makes the binary target and
// Sources/Dendrolith/Core.
import PackageDescription

let package = Package(
    name: "Dendrolith",
    platforms: [.macOS(.v26)],
    targets: [
        .binaryTarget(name: "DendrolithFFI", path: "build/DendrolithFFI.xcframework"),
        // A copy of ~/dev/islands.
        .target(name: "Islands", path: "Sources/Islands"),
        .executableTarget(
            name: "Dendrolith",
            dependencies: ["DendrolithFFI", "Islands"],
            path: "Sources/Dendrolith",
            linkerSettings: [.linkedFramework("CoreFoundation"), .linkedFramework("CoreServices")]
        ),
    ],
    swiftLanguageModes: [.v6]
)
