// swift-tools-version:6.0
import PackageDescription

let package = Package(
    name: "RuneLiteAccounts",
    platforms: [.macOS(.v14)],
    targets: [
        // Everything that can be unit-tested lives here (no UI).
        .target(
            name: "RuneLiteAccountsCore",
            linkerSettings: [.linkedFramework("Security")]
        ),
        // The menu-bar app itself.
        .executableTarget(
            name: "RuneLiteAccounts",
            dependencies: ["RuneLiteAccountsCore"],
            linkerSettings: [
                .linkedFramework("AppKit"),
                .linkedFramework("SwiftUI"),
                .linkedFramework("ServiceManagement"),
            ]
        ),
        .testTarget(
            name: "RuneLiteAccountsCoreTests",
            dependencies: ["RuneLiteAccountsCore"]
        ),
    ],
    swiftLanguageModes: [.v5]
)
