import Foundation

/// What could not be staged, for the sheet to say.
struct LeftOut: Equatable {
  var notMedia: [String] = []
  var couldNotRead: [String] = []
  var overCap = 0
  var noSpace: [String] = []
}

/// A batch of copies the person has not confirmed. Nothing in it is of any use to the app: its
/// manifest does not exist yet, and a killed extension leaves a directory that only the lease
/// protects, and that the app's start sweep removes once the lease is old.
final class PendingBatch {
  let id: String
  let directory: URL
  let createdAt: Date
  fileprivate(set) var files: [StagedFile] = []
  fileprivate(set) var leftOut: LeftOut

  fileprivate init(id: String, directory: URL, createdAt: Date, leftOut: LeftOut) {
    self.id = id
    self.directory = directory
    self.createdAt = createdAt
    self.leftOut = leftOut
  }
}

enum CommitFailure: Error, Equatable {
  /// The snapshot is not what the person saw: an account signed in or out, switched, or changed
  /// household. Nothing is confirmed and the copies are deleted.
  case snapshotChanged
  /// The batch holds nothing to add.
  case nothingStaged
  /// The manifest or the move could not be written; the copies are deleted.
  case cannotWrite
}

/// Copies a share into the App Group folder and hands it to the app (design D8, D12, D14).
///
/// Layout, under `<group>/share-inbox`: a batch is copied into `pending/<batch>/`, where nothing but
/// its lease says it exists. On confirmation it gets an `unconfirmed` manifest, is renamed to
/// `<server-key>/<account-key>/<batch>/` and only then gets the `confirmed` manifest, one atomic
/// rename that is the commit point. The app finds confirmed batches there and moves them into its
/// own staging area (task 5.4).
struct ShareStager {
  static let inboxName = "share-inbox"
  static let pendingName = "pending"
  static let leaseEvery: TimeInterval = 5

  /// The App Group folder.
  let group: URL
  var now: () -> Date = Date.init
  /// The bytes still free on the volume holding a path; nil when it cannot be read.
  var freeSpace: (URL) -> Int64? = ShareStager.systemFreeSpace
  /// Free bytes that must remain after an item (design D12).
  var freeSpaceFloor: Int64 = 1 << 30
  var copier = ChunkedCopier()
  var renamer: (URL, URL) throws -> Void = ShareStager.systemRename

  var inbox: URL { group.appendingPathComponent(Self.inboxName) }

  /// Copies [plan]'s items into a new pending batch. Each file is copied in small pieces and the lease
  /// is renewed while it goes on. [progress] is told the number of items done and the bytes copied so
  /// far, and says whether to go on: a `false` stops the copy and deletes what it made.
  func stage(
    _ plan: ItemPlanner.Plan, progress: @escaping (Int, Int64) -> Bool = { _, _ in true }
  ) async throws -> PendingBatch {
    let id = UUID().uuidString
    let directory = inbox.appendingPathComponent(Self.pendingName).appendingPathComponent(id)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    let batch = PendingBatch(
      id: id, directory: directory, createdAt: now(),
      leftOut: LeftOut(notMedia: plan.notMedia, overCap: plan.overCap))
    renewLease(of: batch)
    var total: Int64 = 0
    var lastLease = now()
    do {
      for (index, item) in plan.items.enumerated() {
        let fileId = "i\(index)"
        let target = directory.appendingPathComponent(fileId)
        var size: Int64 = 0
        var skipped = false
        do {
          try await item.provider.withFile(of: item.typeIdentifier) { source in
            let known = (try? source.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init)
            if let known, let free = self.freeSpace(self.group), free - known < self.freeSpaceFloor {
              batch.leftOut.noSpace.append(item.displayName)
              skipped = true
              return
            }
            size = try self.copier.copy(from: source, to: target) { written in
              if self.now().timeIntervalSince(lastLease) >= Self.leaseEvery {
                self.renewLease(of: batch)
                lastLease = self.now()
              }
              return progress(index, total + written)
            }
          }
        } catch ChunkedCopier.Failure.cancelled {
          throw ChunkedCopier.Failure.cancelled
        } catch {
          batch.leftOut.couldNotRead.append(item.displayName)
          skipped = true
        }
        if skipped { continue }
        total += size
        batch.files.append(
          StagedFile(id: fileId, displayName: item.displayName, mediaType: item.mediaType, size: size))
        if !progress(index + 1, total) { throw ChunkedCopier.Failure.cancelled }
      }
    } catch {
      discard(batch)
      throw error
    }
    return batch
  }

  /// Confirms [batch] for [account]. It reads the snapshot again through [reread] and refuses, and
  /// deletes the copies, when it is not the one the person saw ([generation]). On success the batch is
  /// where the app looks for it and its manifest says `confirmed`.
  func commit(
    _ batch: PendingBatch, account: SnapshotAccount, generation: Int, choices: ConfirmedChoices,
    reread: () -> SnapshotReading
  ) throws -> StagedManifest {
    guard !batch.files.isEmpty else {
      discard(batch)
      throw CommitFailure.nothingStaged
    }
    guard case .usable(let current) = reread(), current.generation == generation,
      current.accounts.contains(account), let household = account.household, let signIn = account.signIn
    else {
      discard(batch)
      throw CommitFailure.snapshotChanged
    }
    let unconfirmed = StagedManifest(
      batchId: batch.id, server: account.server, account: account.account, phase: .unconfirmed,
      createdAt: batch.createdAt, confirmedAt: nil, householdId: household, signIn: signIn,
      choices: nil, items: batch.files)
    let accountDirectory = inbox
      .appendingPathComponent(StagingKey.of(account.server))
      .appendingPathComponent(StagingKey.of(account.account))
    let destination = accountDirectory.appendingPathComponent(batch.id)
    do {
      try write(unconfirmed, in: batch.directory)
      try FileManager.default.createDirectory(at: accountDirectory, withIntermediateDirectories: true)
      try renamer(batch.directory, destination)
    } catch {
      discard(batch)
      try? FileManager.default.removeItem(at: destination)
      throw CommitFailure.cannotWrite
    }
    var confirmed = unconfirmed.withPhase(.confirmed)
    confirmed.confirmedAt = now()
    confirmed.choices = choices
    do {
      try write(confirmed, in: destination)
      try? FileManager.default.removeItem(at: destination.appendingPathComponent("lease"))
    } catch {
      try? FileManager.default.removeItem(at: destination)
      throw CommitFailure.cannotWrite
    }
    return confirmed
  }

  /// Deletes the copies of [batch] and everything about it.
  func discard(_ batch: PendingBatch) {
    try? FileManager.default.removeItem(at: batch.directory)
  }

  func renewLease(of batch: PendingBatch) {
    let milliseconds = Int64((now().timeIntervalSince1970 * 1000).rounded())
    try? Data(String(milliseconds).utf8).write(
      to: batch.directory.appendingPathComponent("lease"), options: .atomic)
  }

  /// Writes `manifest.json` by writing `manifest.json.tmp` whole, flushing it and renaming it over the
  /// name: whoever reads the name sees the old file or the new one, never half of one.
  private func write(_ manifest: StagedManifest, in directory: URL) throws {
    let temporary = directory.appendingPathComponent("manifest.json.tmp")
    let final = directory.appendingPathComponent("manifest.json")
    let data = try manifest.json()
    guard FileManager.default.createFile(atPath: temporary.path, contents: nil) else {
      throw CommitFailure.cannotWrite
    }
    let handle = try FileHandle(forWritingTo: temporary)
    try handle.write(contentsOf: data)
    try handle.synchronize()
    try handle.close()
    try renamer(temporary, final)
  }

  static func systemRename(_ from: URL, _ to: URL) throws {
    if Darwin.rename(from.path, to.path) != 0 {
      throw NSError(domain: NSPOSIXErrorDomain, code: Int(errno))
    }
  }

  static func systemFreeSpace(_ url: URL) -> Int64? {
    let values = try? url.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
    return values?.volumeAvailableCapacityForImportantUsage
  }
}
