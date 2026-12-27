import Darwin
import Foundation

/// One stable read of a direct entry in the already verified private folder.
struct OfflineSnapshot {
  let name: String
  let identity: String
  let data: Data

  // Reject links and files replaced or changed while the descriptor was open.
  static func read(_ directory: Int32, _ file: String) throws -> OfflineSnapshot? {
    guard !file.isEmpty, !file.hasPrefix("."), !file.contains("/"), !file.contains("\0")
    else { return nil }
    let existing = openat(directory, file, O_RDONLY | O_NOFOLLOW | O_NONBLOCK)
    guard existing >= 0 else { return nil }
    defer { Darwin.close(existing) }
    var info = stat()
    guard fstat(existing, &info) == 0, (info.st_mode & S_IFMT) == S_IFREG,
      info.st_nlink == 1, info.st_size >= 0, info.st_size <= 16 * 1024 * 1024
    else { return nil }
    guard exactName(existing, file) != nil else { return nil }
    let handle = FileHandle(fileDescriptor: existing, closeOnDealloc: false)
    let data = try handle.read(upToCount: Int(info.st_size) + 1) ?? Data()
    guard let actual = exactName(existing, file) else { return nil }
    var after = stat()
    guard data.count == Int(info.st_size),
      fstatat(directory, file, &after, AT_SYMLINK_NOFOLLOW) == 0,
      after.st_dev == info.st_dev, after.st_ino == info.st_ino, after.st_nlink == 1,
      after.st_size == info.st_size,
      after.st_ctimespec.tv_sec == info.st_ctimespec.tv_sec,
      after.st_ctimespec.tv_nsec == info.st_ctimespec.tv_nsec
    else { return nil }
    let birth = info.st_birthtimespec
    let identity = "\(info.st_dev):\(info.st_ino):\(info.st_gen):\(birth.tv_sec):\(birth.tv_nsec)"
    return OfflineSnapshot(name: actual, identity: identity, data: data)
  }

  // Exchange two complete entries without a gap at the original path. Never unlink
  // the displaced inode: an editor can still have it open after the exchange.
  static func update(
    _ directory: Int32, _ archive: Int32, _ file: String, _ entry: String,
    _ original: Data, _ incoming: Data, beforeRestore: () throws -> Void = {},
    beforeReturn: () throws -> Void = {}, beforeExchange: () throws -> Void = {}
  ) throws -> Bool {
    guard incoming.count <= 16 * 1024 * 1024,
      let first = try read(directory, file), first.identity == entry, first.data == original
    else { return false }
    let slot = UUID().uuidString
    guard mkdirat(archive, slot, 0o700) == 0 else { return false }
    let recovery = openat(archive, slot, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
    guard recovery >= 0 else { return false }
    defer { Darwin.close(recovery) }
    let output = openat(recovery, file, O_WRONLY | O_CREAT | O_EXCL | O_NOFOLLOW, 0o600)
    guard output >= 0 else { return false }
    defer { Darwin.close(output) }
    try FileHandle(fileDescriptor: output, closeOnDealloc: false).write(contentsOf: incoming)
    guard fsync(output) == 0,
      let staged = try read(recovery, file), staged.data == incoming,
      let current = try read(directory, file), current.identity == entry, current.data == original
    else { return false }
    // A move to a new name would erase a last-instant case-only rename.
    // Swap keeps both entry spellings, so check the installed descriptor too.
    var stagedInfo = stat()
    guard fstat(output, &stagedInfo) == 0 else { return false }
    try beforeExchange()
    guard renameatx_np(directory, file, recovery, file, UInt32(RENAME_SWAP)) == 0
    else { return false }
    let displaced = try? read(recovery, file)
    let actual = spellingOf(directory, stagedInfo)
    guard actual?.utf8.elementsEqual(file.utf8) == true, let displaced else {
      // Preserve spelling even if Finder renames again during rollback.
      // Keep both paths populated throughout, including on read failure.
      func occupies(_ parent: Int32, _ name: String, _ expected: stat) -> Bool {
        var info = stat()
        return fstatat(parent, name, &info, AT_SYMLINK_NOFOLLOW) == 0 &&
          info.st_dev == expected.st_dev && info.st_ino == expected.st_ino
      }
      var originalInfo = stat()
      guard let spelling = actual, occupies(directory, spelling, stagedInfo),
        fstatat(recovery, file, &originalInfo, AT_SYMLINK_NOFOLLOW) == 0
      else { return false }
      var rollbackName = spelling
      try beforeRestore()
      if renameatx_np(directory, spelling, recovery, file, UInt32(RENAME_SWAP)) != 0 {
        guard errno == ENOENT, let renamed = spellingOf(directory, stagedInfo),
          renamed.lowercased() == spelling.lowercased(),
          renameatx_np(directory, renamed, recovery, file, UInt32(RENAME_SWAP)) == 0
        else { return false }
        rollbackName = renamed
      }
      // If the swap caught an editor save instead of the unchanged candidate,
      // return that save unless another editor already replaced the alias.
      if !occupies(recovery, file, stagedInfo) || (try? read(recovery, file))?.data != incoming {
        var candidate = stat()
        guard fstatat(recovery, file, &candidate, AT_SYMLINK_NOFOLLOW) == 0,
          occupies(directory, rollbackName, originalInfo)
        else { return false }
        try beforeReturn()
        guard renameatx_np(directory, rollbackName, recovery, file, UInt32(RENAME_SWAP)) == 0
        else { return false }
        // A save can replace the original between the guard and the swap.
        // Return that newer save once, only while our candidate still occupies
        // the paired name. Keep both entries and report a conflict in all cases.
        if !occupies(recovery, file, originalInfo) && occupies(directory, rollbackName, candidate) {
          _ = renameatx_np(directory, rollbackName, recovery, file, UInt32(RENAME_SWAP))
        }
      }
      return false
    }
    guard let installed = try read(directory, file), installed.identity == staged.identity,
      installed.data == incoming
    else { return false }
    return displaced.identity == entry && displaced.data == original
  }

  // Verify post-swap spelling independently of F_GETPATH. Read the actual
  // directory record of the staged inode using a private directory offset.
  private static func spellingOf(_ directory: Int32, _ item: stat) -> String? {
    let fd = openat(directory, ".", O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
    guard fd >= 0 else { return nil }
    guard let stream = fdopendir(fd) else {
      Darwin.close(fd)
      return nil
    }
    defer { closedir(stream) }
    while let record = readdir(stream) {
      if record.pointee.d_ino != item.st_ino { continue }
      let length = Int(record.pointee.d_namlen)
      return withUnsafeBytes(of: record.pointee.d_name) {
        String(bytes: $0.prefix(length), encoding: .utf8)
      }
    }
    return nil
  }

  // Swift String equality accepts canonical equivalents. Consent requires exact bytes.
  private static func exactName(_ descriptor: Int32, _ requested: String) -> String? {
    guard let actual = entryName(descriptor), actual.utf8.elementsEqual(requested.utf8)
    else { return nil }
    return actual
  }

  private static func entryName(_ descriptor: Int32) -> String? {
    var path = [CChar](repeating: 0, count: Int(MAXPATHLEN))
    guard fcntl(descriptor, F_GETPATH, &path) == 0,
      let actual = String(validatingUTF8: path)?.split(separator: "/").last
    else { return nil }
    return String(actual)
  }
}

/// Invoked only after opening the private destination and checking its device and inode.
enum OfflineEnrollment {
  enum Failure: Error { case changed }

  /// A stop names the exact binding it saved, so a late one cannot detach a replacement.
  static func matches(_ saved: [String: String], identity: String, pairing: String?) -> Bool {
    saved["identity"] == identity && saved["pairing"] == pairing
  }

  static func mark(_ saved: [String: String], expected: String, pairing: String) throws
    -> [String: String]
  {
    guard saved["identity"] == expected, saved["pairing"] == nil, saved["controlled"] == nil,
      let id = UUID(uuidString: pairing), id.uuid.6 >> 4 == 7, id.uuid.8 >> 6 == 2
    else { throw Failure.changed }
    var marked = saved
    marked["controlled"] = "1"
    marked["pairing"] = pairing
    return marked
  }
}
