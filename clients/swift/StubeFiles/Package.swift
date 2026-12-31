// swift-tools-version: 6.0
import PackageDescription

let package = Package(
    name: "StubeFiles", platforms: [.macOS(.v14), .iOS(.v17)],
    products: [.library(name: "StubeFiles", targets: ["StubeFiles"])],
    dependencies: [.package(path: "../StubeAPI")],
    targets: [
        .target(name: "StubeFiles", dependencies: ["StubeAPI"]),
        .testTarget(name: "StubeFilesTests", dependencies: ["StubeFiles", "StubeAPI"]),
    ])
