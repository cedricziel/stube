// From macos, run swiftc Runner/OfflineSnapshot.swift Tests/OfflineSnapshotTest.swift -o /tmp/stube-snapshot-test && /tmp/stube-snapshot-test
import Darwin
import Foundation

@main
struct OfflineSnapshotTest {
  static func main() throws {
    let root = try FileManager.default.url(
      for: .itemReplacementDirectory, in: .userDomainMask,
      appropriateFor: FileManager.default.temporaryDirectory, create: true)
    defer { try? FileManager.default.removeItem(at: root) }
    let directory = Darwin.open(root.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
    precondition(directory >= 0)
    defer { Darwin.close(directory) }
    let name = "Trip.txt"
    let path = root.appendingPathComponent(name)
    let bytes = Data("train".utf8)
    try bytes.write(to: path)
    let first = try OfflineSnapshot.read(directory, name)!
    let same = try OfflineSnapshot.read(directory, name)!
    precondition(first.identity == same.identity && first.data == bytes)
    try bytes.write(to: path, options: .atomic)
    let replacement = try OfflineSnapshot.read(directory, name)!
    precondition(first.identity != replacement.identity && replacement.data == bytes)
    let alias = try OfflineSnapshot.read(directory, "trip.txt")
    precondition(alias == nil)

    let composed = "Caf\u{e9}.txt"
    let decomposed = "Cafe\u{301}.txt"
    let fd = openat(directory, composed, O_WRONLY | O_CREAT | O_EXCL, 0o600)
    precondition(fd >= 0)
    Darwin.close(fd)
    let exact = try OfflineSnapshot.read(directory, composed)
    let alternate = try OfflineSnapshot.read(directory, decomposed)
    precondition(exact != nil && alternate == nil)

    precondition(symlinkat(name, directory, "link") == 0)
    let symlink = try OfflineSnapshot.read(directory, "link")
    precondition(symlink == nil)
    precondition(linkat(directory, name, directory, "second", 0) == 0)
    let linked = try OfflineSnapshot.read(directory, name)
    precondition(linked == nil)
  }
}
