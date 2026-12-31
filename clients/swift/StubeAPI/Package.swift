// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "StubeAPI", platforms: [.macOS(.v14), .iOS(.v17), .tvOS(.v17), .watchOS(.v10)],
    products: [.library(name: "StubeAPI", targets: ["StubeAPI"])],
    targets: [
        .target(name: "StubeAPI"),
        .testTarget(name: "StubeAPITests", dependencies: ["StubeAPI"]),
    ])
