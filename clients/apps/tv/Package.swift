// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "TVMedia", platforms: [.macOS(.v14)],
    dependencies: [.package(path: "../../swift/StubeAPI")],
    targets: [
        .target(
            name: "TVMedia", dependencies: ["StubeAPI"], path: "Sources",
            exclude: ["TV.swift", "Player.swift", "AlbumViewer.swift", "Assets.xcassets"]),
        .testTarget(name: "MediaTests", dependencies: ["TVMedia"], path: "Tests"),
    ])
