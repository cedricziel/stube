// From macos, run swiftc Runner/OfflineSnapshot.swift Tests/OfflineSnapshotTest.swift -o /tmp/stube-snapshot-test && /tmp/stube-snapshot-test
import Darwin
import Foundation

@main
struct OfflineSnapshotTest {
  static func main() throws {
    let original = ["folder": "home", "name": "Stube-test", "identity": "1:23"]
    let pairing = "018f9ace-8123-7abc-b123-123456789abc"
    let marked = try OfflineEnrollment.mark(original, expected: "1:23", pairing: pairing)
    precondition(marked["controlled"] == "1" && marked["pairing"] == pairing && marked["identity"] == "1:23")
    for (binding, expected, id) in [
      (original, "1:24", pairing), (marked, "1:23", UUID().uuidString),
      (original, "1:23", "bad"), (marked, "1:23", pairing)
    ] {
      precondition((try? OfflineEnrollment.mark(binding, expected: expected, pairing: id)) == nil)
    }

    precondition(OfflineEnrollment.matches(original, identity: "1:23", pairing: nil))
    precondition(OfflineEnrollment.matches(marked, identity: "1:23", pairing: pairing))
    for (binding, identity, id) in [
      (original, "1:24", nil), (original, "1:23", pairing), (marked, "1:23", nil),
      (marked, "1:24", pairing), (marked, "1:23", UUID().uuidString)
    ] as [([String: String], String, String?)] {
      precondition(!OfflineEnrollment.matches(binding, identity: identity, pairing: id))
    }

    // Pass a parent on case-sensitive APFS to exercise the ENOENT fallback.
    // Foundation can choose a replacement directory outside TMPDIR.
    let root: URL
    if CommandLine.arguments.count == 2 {
      let parent = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
      root = parent.appendingPathComponent(UUID().uuidString, isDirectory: true)
      try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false)
    } else {
      root = try FileManager.default.url(
        for: .itemReplacementDirectory, in: .userDomainMask,
        appropriateFor: FileManager.default.temporaryDirectory, create: true)
    }
    defer { try? FileManager.default.removeItem(at: root) }
    let directory = Darwin.open(root.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
    precondition(directory >= 0)
    defer { Darwin.close(directory) }
    let name = "Trip.txt"
    let path = root.appendingPathComponent(name)
    let bytes = Data("train".utf8)
    try bytes.write(to: path)
    if CommandLine.arguments.count == 2 {
      let distinct = openat(directory, "trip.txt", O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
      precondition(distinct >= 0, "Expected a case-sensitive directory")
      Darwin.close(distinct)
      precondition(unlinkat(directory, "trip.txt", 0) == 0)
    }
    let first = try OfflineSnapshot.read(directory, name)!
    let same = try OfflineSnapshot.read(directory, name)!
    precondition(first.identity == same.identity && first.data == bytes)
    try bytes.write(to: path, options: .atomic)
    let replacement = try OfflineSnapshot.read(directory, name)!
    precondition(first.identity != replacement.identity && replacement.data == bytes)
    let alias = try OfflineSnapshot.read(directory, "trip.txt")
    precondition(alias == nil)

    let archiveURL = root.appendingPathComponent("Recovery")
    try FileManager.default.createDirectory(at: archiveURL, withIntermediateDirectories: false)
    let archive = Darwin.open(archiveURL.path, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
    precondition(archive >= 0)
    defer { Darwin.close(archive) }
    let incoming = Data("plane".utf8)
    let stale = try OfflineSnapshot.update(directory, archive, name, first.identity, bytes, incoming)
    precondition(!stale)
    let updated = try OfflineSnapshot.update(directory, archive, name, replacement.identity, bytes, incoming)
    precondition(updated)
    let next = try OfflineSnapshot.read(directory, name)!
    precondition(next.data == incoming)
    let edit = Data("late edit".utf8)
    let raced = try OfflineSnapshot.update(directory, archive, name, next.identity, incoming, bytes, beforeExchange: {
      try edit.write(to: path, options: .atomic)
    })
    precondition(!raced)
    let saved = try FileManager.default.contentsOfDirectory(at: archiveURL, includingPropertiesForKeys: nil)
      .map { try Data(contentsOf: $0.appendingPathComponent(name)) }
    precondition(saved.contains(edit) && saved.contains(bytes))

    let beforeCase = try OfflineSnapshot.read(directory, name)!
    let previousSlots = Set(try FileManager.default.contentsOfDirectory(atPath: archiveURL.path))
    let changedCase = try OfflineSnapshot.update(directory, archive, name, beforeCase.identity, bytes, incoming, beforeExchange: {
      precondition(renameat(directory, name, directory, "trip.txt") == 0)
    })
    let lower = try OfflineSnapshot.read(directory, "trip.txt")
    precondition(!changedCase && lower?.identity == beforeCase.identity && lower?.data == bytes)
    let slots = Set(try FileManager.default.contentsOfDirectory(atPath: archiveURL.path))
    let newSlots = slots.subtracting(previousSlots)
    precondition(newSlots.count == 1)
    let stagedURL = archiveURL.appendingPathComponent(newSlots.first!).appendingPathComponent(name)
    let retained = try Data(contentsOf: stagedURL)
    precondition(retained == incoming)
    precondition(renameat(directory, "trip.txt", directory, name) == 0)

    let beforeLink = try OfflineSnapshot.read(directory, name)!
    let refused = try OfflineSnapshot.update(directory, archive, name, beforeLink.identity, bytes, incoming, beforeExchange: {
      try FileManager.default.removeItem(at: path)
      precondition(symlinkat("other", directory, name) == 0)
    })
    precondition(!refused)
    let target = try FileManager.default.destinationOfSymbolicLink(atPath: path.path)
    precondition(target == "other")
    try FileManager.default.removeItem(at: path)
    try bytes.write(to: path)

    let beforeHardLink = try OfflineSnapshot.read(directory, name)!
    let hardLinked = try OfflineSnapshot.update(directory, archive, name, beforeHardLink.identity, bytes, incoming, beforeExchange: {
      precondition(linkat(directory, name, directory, "late-link", 0) == 0)
    })
    precondition(!hardLinked)
    let stillOriginal = try Data(contentsOf: path)
    precondition(stillOriginal == bytes)
    precondition(unlinkat(directory, "late-link", 0) == 0)

    let caseDuringRestore = try OfflineSnapshot.update(
      directory, archive, name, beforeHardLink.identity, bytes, incoming,
      beforeRestore: { precondition(renameat(directory, name, directory, "trip.txt") == 0) },
      beforeExchange: {
        precondition(linkat(directory, name, directory, "case-link", 0) == 0)
      })
    let renamed = try Data(contentsOf: root.appendingPathComponent("trip.txt"))
    precondition(!caseDuringRestore && renamed == bytes)
    precondition(unlinkat(directory, "case-link", 0) == 0)
    let spelling = try OfflineSnapshot.read(directory, "trip.txt")
    precondition(spelling?.identity == beforeHardLink.identity)
    precondition(renameat(directory, "trip.txt", directory, name) == 0)

    let renamedEdit = Data("renamed edit".utf8)
    let renamedRollbackEdit = try OfflineSnapshot.update(
      directory, archive, name, beforeHardLink.identity, bytes, incoming,
      beforeRestore: {
        precondition(renameat(directory, name, directory, "trip.txt") == 0)
        let editor = openat(directory, "trip.txt", O_WRONLY | O_TRUNC | O_NOFOLLOW)
        precondition(editor >= 0)
        defer { Darwin.close(editor) }
        try FileHandle(fileDescriptor: editor, closeOnDealloc: false).write(contentsOf: renamedEdit)
      },
      beforeExchange: {
        precondition(linkat(directory, name, directory, "rename-link", 0) == 0)
      })
    let renamedWinner = try Data(contentsOf: root.appendingPathComponent("trip.txt"))
    precondition(!renamedRollbackEdit && renamedWinner == renamedEdit)
    precondition(unlinkat(directory, "trip.txt", 0) == 0)
    precondition(unlinkat(directory, "rename-link", 0) == 0)
    try bytes.write(to: path)
    let beforeSecondSave = try OfflineSnapshot.read(directory, name)!

    let latest = Data("second save".utf8)
    var linkedForRollback = false
    let restored = try OfflineSnapshot.update(
      directory, archive, name, beforeSecondSave.identity, bytes, incoming,
      beforeRestore: { try latest.write(to: path, options: .atomic) },
      beforeExchange: {
        precondition(linkat(directory, name, directory, "rollback-link", 0) == 0)
        linkedForRollback = true
      })
    precondition(linkedForRollback, "The second save did not reach the exchange")
    let winner = try Data(contentsOf: path)
    let earlier = try Data(contentsOf: root.appendingPathComponent("rollback-link"))
    precondition(!restored && winner == latest && earlier == bytes)
    precondition(unlinkat(directory, "rollback-link", 0) == 0)

    let middleSave = Data("middle save".utf8)
    let lastSave = Data("third save".utf8)
    let second = try OfflineSnapshot.read(directory, name)!
    let saveDuringFinalSwap = try OfflineSnapshot.update(
      directory, archive, name, second.identity, latest, incoming,
      beforeRestore: { try middleSave.write(to: path, options: .atomic) },
      beforeReturn: { try lastSave.write(to: path, options: .atomic) },
      beforeExchange: {
        precondition(linkat(directory, name, directory, "final-link", 0) == 0)
      })
    let finalWinner = try Data(contentsOf: path)
    let finalSlots = try FileManager.default.contentsOfDirectory(at: archiveURL, includingPropertiesForKeys: nil)
    let retainedEdits = finalSlots.compactMap { try? Data(contentsOf: $0.appendingPathComponent(name)) }
    precondition(!saveDuringFinalSwap && finalWinner == lastSave && retainedEdits.contains(middleSave))
    precondition(unlinkat(directory, "final-link", 0) == 0)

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
