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

  // Swift String equality accepts canonical equivalents. Consent requires exact bytes.
  private static func exactName(_ descriptor: Int32, _ requested: String) -> String? {
    var path = [CChar](repeating: 0, count: Int(MAXPATHLEN))
    guard fcntl(descriptor, F_GETPATH, &path) == 0,
      let actual = String(validatingUTF8: path)?.split(separator: "/").last,
      actual.utf8.elementsEqual(requested.utf8)
    else { return nil }
    return String(actual)
  }
}
