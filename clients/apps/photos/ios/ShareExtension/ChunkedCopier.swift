import Foundation

/// Copies a file in small pieces, so the extension's memory use does not depend on the file's size
/// (an extension runs under a tight, OS-controlled memory limit). No decoding, hashing or conversion:
/// the bytes the sender gave are the bytes written.
struct ChunkedCopier {
  /// The most bytes held at once.
  let chunkSize: Int

  init(chunkSize: Int = 256 * 1024) { self.chunkSize = chunkSize }

  enum Failure: Error, Equatable {
    case cannotRead
    case cannotWrite
    /// The disk filled up while writing.
    case noSpace
    case cancelled
  }

  /// A failure of the write path as the sheet should name it: a full disk is not the photo's fault.
  static func classify(_ error: Error) -> Failure {
    if let failure = error as? Failure { return failure }
    let ns = error as NSError
    let full =
      (ns.domain == NSPOSIXErrorDomain && ns.code == Int(ENOSPC))
      || (ns.domain == NSCocoaErrorDomain && ns.code == NSFileWriteOutOfSpaceError)
    return full ? .noSpace : .cannotWrite
  }

  /// Copies [source] to [destination] (which must not exist) and returns the bytes written. The
  /// copy is flushed to the disk before this returns; a failure or a cancellation removes the
  /// partial file. [progress] gets the running total after every piece and may say stop.
  @discardableResult
  func copy(
    from source: URL, to destination: URL, progress: (Int64) -> Bool = { _ in true }
  ) throws -> Int64 {
    guard let reader = try? FileHandle(forReadingFrom: source) else { throw Failure.cannotRead }
    defer { try? reader.close() }
    // Created exclusively, and through open(2) so a full disk at creation says so (a `createFile`
    // that returns false has dropped the reason).
    let descriptor = Darwin.open(destination.path, O_WRONLY | O_CREAT | O_EXCL, 0o600)
    guard descriptor >= 0 else {
      throw Self.classify(NSError(domain: NSPOSIXErrorDomain, code: Int(errno)))
    }
    let writer = FileHandle(fileDescriptor: descriptor, closeOnDealloc: true)
    var written: Int64 = 0
    do {
      while true {
        let piece: Data?
        do {
          piece = try autoreleasepool { try reader.read(upToCount: chunkSize) }
        } catch {
          // A source that opened and then fails to read is the photo's fault, not the disk's.
          throw Failure.cannotRead
        }
        guard let piece, !piece.isEmpty else { break }
        try writer.write(contentsOf: piece)
        written += Int64(piece.count)
        if !progress(written) { throw Failure.cancelled }
      }
      try writer.synchronize()
      try writer.close()
      return written
    } catch let failure as Failure {
      try? writer.close()
      try? FileManager.default.removeItem(at: destination)
      throw failure
    } catch {
      try? writer.close()
      try? FileManager.default.removeItem(at: destination)
      throw Self.classify(error)
    }
  }
}
