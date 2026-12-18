// swift-tools-version: 5.10
import PackageDescription

let package = Package(
    name: "HarnessGroupApp",
    platforms: [
        .macOS(.v14),
    ],
    products: [
        .executable(name: "HarnessGroup", targets: ["HarnessGroup"]),
    ],
    targets: [
        .executableTarget(
            name: "HarnessGroup",
            path: "Sources"
        ),
        .testTarget(
            name: "HarnessGroupTests",
            dependencies: ["HarnessGroup"],
            path: "Tests"
        ),
    ]
)
