// From macos, run swiftc Runner/PhotosExport.swift Tests/PhotosExportTest.swift -o /tmp/photos-export-test && /tmp/photos-export-test
import Foundation

@main
struct PhotosExportTest {
  static func main() throws {
    let manager = FileManager.default
    let root = manager.temporaryDirectory.appendingPathComponent("stube-photos-" + UUID().uuidString)
    let output = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try manager.createDirectory(at: root, withIntermediateDirectories: false)
    defer { try? manager.removeItem(at: root) }
    try manager.createDirectory(at: output, withIntermediateDirectories: false)
    defer { try? manager.removeItem(at: output) }
    let source = root.appendingPathComponent("Trip 2026-12-27 15.12.40.zip")
    let target = output.appendingPathComponent("Trip.zip")
    let bytes = Data([80, 75, 5, 6] + Array(repeating: UInt8(0), count: 18))
    try bytes.write(to: source)

    func attempt(_ url: URL, current: Bool) throws -> Bool {
      try PhotosExport(source: source, destination: url).publish(ifCurrent: current)
    }

    // mac_save_cancel_and_revocation
    let stale = try attempt(target, current: false)
    precondition(!stale && !manager.fileExists(atPath: target.path))
    let old = Data("old".utf8)
    try old.write(to: target)


    // mac_save_unsafe_destination
    let link = output.appendingPathComponent("link.zip")
    try manager.createSymbolicLink(at: link, withDestinationURL: target)
    let directory = output.appendingPathComponent("folder.zip")
    try manager.createDirectory(at: directory, withIntermediateDirectories: false)
    for url in [target, link, directory, source, output.appendingPathComponent("wrong.txt")] {
      do {
        _ = try attempt(url, current: true)
        preconditionFailure("Accepted an unsafe destination")
      } catch PhotosExport.Failure.unavailable {}
    }
    try manager.removeItem(at: target)
    let pending = try PhotosExport(source: source, destination: target)
    try Data("changed".utf8).write(to: target, options: .atomic)
    do {
      _ = try pending.publish(ifCurrent: true)
      preconditionFailure("Replaced a changed destination")
    } catch PhotosExport.Failure.unavailable {}

    // mac_save_complete_only
    let changed = manager.contents(atPath: target.path)
    precondition(changed == Data("changed".utf8))
    let fresh = output.appendingPathComponent("New.zip")
    let saved = try attempt(fresh, current: true)
    precondition(saved && manager.contents(atPath: fresh.path) == bytes)
  }
}
