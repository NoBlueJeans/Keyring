// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "Keyring",
    platforms: [.macOS(.v14)],
    targets: [
        // Everything that can be unit-tested lives here (no UI).
        .target(
            name: "KeyringCore",
            linkerSettings: [.linkedFramework("Security")]
        ),
        // The menu-bar app itself.
        .executableTarget(
            name: "Keyring",
            dependencies: ["KeyringCore"],
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("SwiftUI"),
                .linkedFramework("ServiceManagement"),
            ]
        ),
        .testTarget(
            name: "KeyringCoreTests",
            dependencies: ["KeyringCore"]
        ),
    ],
    swiftLanguageModes: [.v5]
)
