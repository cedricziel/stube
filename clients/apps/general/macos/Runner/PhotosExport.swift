import Darwin
import Foundation

/// A complete private copy on the destination volume, ready for atomic publication.
final class PhotosExport {
  enum Failure: Error { case unavailable }

  private let directory: URL
  private let staged: URL
  private let destination: URL

  private static func regularSource(_ source: URL) -> Bool {
    var info = stat()
    return lstat(source.path, &info) == 0 && (info.st_mode & S_IFMT) == S_IFREG
  }

  init(source: URL, destination: URL) throws {
    let manager = FileManager.default
    let folder = source.deletingLastPathComponent()
    guard source.isFileURL, source.pathExtension == "zip",
      folder.lastPathComponent.hasPrefix("stube-photos-"),
      folder.resolvingSymlinksInPath().deletingLastPathComponent().path
        == manager.temporaryDirectory.resolvingSymlinksInPath().path,
      Self.regularSource(source),
      destination.isFileURL, destination.pathExtension.lowercased() == "zip",
      !destination.resolvingSymlinksInPath().path.hasPrefix(
        folder.resolvingSymlinksInPath().path + "/")
    else { throw Failure.unavailable }
    self.destination = destination
    var info = stat()
    guard lstat(destination.path, &info) != 0, errno == ENOENT else { throw Failure.unavailable }
    directory = try manager.url(
      for: .itemReplacementDirectory, in: .userDomainMask,
      appropriateFor: destination, create: true)
    staged = directory.appendingPathComponent(source.lastPathComponent)
    do {
      try manager.copyItem(at: source, to: staged)
    } catch {
      try? manager.removeItem(at: directory)
      throw error
    }
  }

  deinit {
    try? FileManager.default.removeItem(at: directory)
  }

  func publish(ifCurrent current: Bool) throws -> Bool {
    guard current else { return false }
    guard renamex_np(staged.path, destination.path, UInt32(RENAME_EXCL)) == 0 else {
      throw Failure.unavailable
    }
    return true
  }
}
