// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "TVMedia", platforms: [.macOS(.v14)],
    targets: [
        .target(name: "TVMedia", path: "Sources", exclude: ["TV.swift", "Player.swift", "Assets.xcassets"]),
        .testTarget(name: "MediaTests", dependencies: ["TVMedia"], path: "Tests"),
    ])
