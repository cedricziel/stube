import Foundation

/// What could not be staged, for the sheet to say.
struct LeftOut: Equatable {
  var notMedia: [String] = []
  var couldNotRead: [String] = []
  var overCap = 0
  var noSpace: [String] = []
  /// Items that would take what waits in the inbox over the limit.
  var overTotal: [String] = []
  /// Items whose copy could not be written for a reason other than a full disk.
  var couldNotStore: [String] = []
}

/// A batch of copies the person has not confirmed. Nothing in it is of any use to the app: it has no
/// manifest while it is copied, at most an `unconfirmed` one in the moment of a confirmation, and a
/// killed extension leaves a directory that only the lease protects, and that the app's start sweep
/// removes once the lease (or, with none, the folder's own time) is old.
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
  /// This batch was confirmed (or already ended) by an earlier call: nothing is touched, least of all
  /// what that call confirmed.
  case alreadyEnded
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
  /// The most bytes that may wait in the inbox, this share included (design D12).
  var totalCap: Int64 = 5 << 30
  var copier = ChunkedCopier()
  /// Marks a folder as not to be backed up.
  var excludeFromBackup: (URL) throws -> Void = ShareStager.systemExclude
  /// The bytes held under a folder, leaving out what is under the second URL (this share's own copies).
  var inboxBytes: (URL, URL?) -> Int64 = ShareStager.systemInboxBytes
  var renamer: (URL, URL) throws -> Void = ShareStager.systemRename
  /// Waits between two renewals of a lease that nothing else renews.
  var leaseSleep: (TimeInterval) async -> Void = ShareStager.systemSleep

  var inbox: URL { group.appendingPathComponent(Self.inboxName) }

  /// Copies [plan]'s items into a new pending batch. Each file is copied in small pieces and the lease
  /// is renewed while it goes on. [progress] is told the number of items done and the bytes copied so
  /// far, and says whether to go on: a `false` stops the copy and deletes what it made.
  func stage(
    _ plan: ItemPlanner.Plan, progress: @escaping (Int, Int64) -> Bool = { _, _ in true }
  ) async throws -> PendingBatch {
    let id = UUID().uuidString
    let directory = inbox.appendingPathComponent(Self.pendingName).appendingPathComponent(id)
    // Before the first byte: the copies never reach a backup. When that cannot be set, nothing is staged.
    do {
      try FileManager.default.createDirectory(at: inbox, withIntermediateDirectories: true)
      try excludeFromBackup(inbox)
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    } catch {
      try? FileManager.default.removeItem(at: directory)
      throw ChunkedCopier.Failure.cannotWrite
    }
    let batch = PendingBatch(
      id: id, directory: directory, createdAt: now(),
      leftOut: LeftOut(notMedia: plan.notMedia, overCap: plan.overCap))
    renewLease(of: batch)
    // An item still coming from iCloud makes no progress to renew the lease from.
    let ticker = Task {
      while !Task.isCancelled {
        await self.leaseSleep(Self.leaseEvery)
        if !Task.isCancelled { self.renewLease(of: batch) }
      }
    }
    defer { ticker.cancel() }
    var total: Int64 = 0
    var lastLease = now()
    // Set by this task's own cancellation, which reaches the copy on the provider's thread.
    let cancelled = CancelFlag()
    do {
      for (index, item) in plan.items.enumerated() {
        if Task.isCancelled { throw ChunkedCopier.Failure.cancelled }
        // What the other shares of the inbox hold, read again for every item: another extension
        // process may be copying too, and no lock spans processes, so the cap can still be passed by
        // what two copies write between two reads (the free-space floor keeps the phone safe).
        let waiting = inboxBytes(inbox, directory)
        let fileId = "i\(index)"
        let target = directory.appendingPathComponent(fileId)
        var size: Int64 = 0
        var skipped = false
        var overTotal = false
        do {
          try await withTaskCancellationHandler {
            try await item.provider.withFile(of: item.typeIdentifier) { source in
              let known = (try? source.resourceValues(forKeys: [.fileSizeKey]).fileSize).map(Int64.init)
              if let known, let free = self.freeSpace(self.group), free - known < self.freeSpaceFloor {
                batch.leftOut.noSpace.append(item.displayName)
                skipped = true
                return
              }
              if let known, waiting + total + known > self.totalCap {
                batch.leftOut.overTotal.append(item.displayName)
                skipped = true
                return
              }
              size = try self.copier.copy(from: source, to: target) { written in
                if cancelled.isSet { return false }
                if waiting + total + written > self.totalCap {
                  overTotal = true
                  return false
                }
                if self.now().timeIntervalSince(lastLease) >= Self.leaseEvery {
                  self.renewLease(of: batch)
                  lastLease = self.now()
                }
                return progress(index, total + written)
              }
            }
          } onCancel: {
            cancelled.set()
          }
        } catch ChunkedCopier.Failure.cancelled where overTotal {
          batch.leftOut.overTotal.append(item.displayName)
          skipped = true
        } catch ChunkedCopier.Failure.cancelled {
          throw ChunkedCopier.Failure.cancelled
        } catch is CancellationError {
          throw ChunkedCopier.Failure.cancelled
        } catch ChunkedCopier.Failure.noSpace {
          batch.leftOut.noSpace.append(item.displayName)
          skipped = true
        } catch ChunkedCopier.Failure.cannotWrite {
          batch.leftOut.couldNotStore.append(item.displayName)
          skipped = true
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
    // A second call for a batch that already moved or ended finds nothing here and touches nothing:
    // what the first call confirmed stays.
    guard FileManager.default.fileExists(atPath: batch.directory.path) else {
      throw CommitFailure.alreadyEnded
    }
    guard !batch.files.isEmpty else {
      discard(batch)
      throw CommitFailure.nothingStaged
    }
    guard case .usable(let current) = reread(), current.generation == generation,
      current.accounts.contains(where: { $0.isSameSignIn(as: account) }), let household = account.household, let signIn = account.signIn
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
      // Nothing of this call is at [destination]: a rename that failed made nothing there.
      discard(batch)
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

  /// Deletes pending batches nobody is copying any more: a killed extension leaves one behind. A batch
  /// whose lease was renewed within [age] seconds is still being copied and is left alone.
  func sweepStalePending(olderThan age: TimeInterval = 60) {
    let pending = inbox.appendingPathComponent(Self.pendingName)
    let batches =
      (try? FileManager.default.contentsOfDirectory(
        at: pending, includingPropertiesForKeys: [.contentModificationDateKey])) ?? []
    for directory in batches {
      let alive = leaseTime(of: directory).map { now().timeIntervalSince($0) < age } ?? false
      if !alive { try? FileManager.default.removeItem(at: directory) }
    }
  }

  /// When the batch's lease was last renewed; the folder's own change time stands in for a lease
  /// that is not there yet or cannot be read.
  private func leaseTime(of directory: URL) -> Date? {
    if let text = try? String(contentsOf: directory.appendingPathComponent("lease"), encoding: .utf8),
      let milliseconds = Double(text.trimmingCharacters(in: .whitespacesAndNewlines))
    {
      return Date(timeIntervalSince1970: milliseconds / 1000)
    }
    return (try? directory.resourceValues(forKeys: [.contentModificationDateKey]))?
      .contentModificationDate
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

  static func systemSleep(_ seconds: TimeInterval) async {
    try? await Task.sleep(nanoseconds: UInt64(seconds * 1_000_000_000))
  }

  static func systemExclude(_ folder: URL) throws {
    var url = folder
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try url.setResourceValues(values)
    let check = try url.resourceValues(forKeys: [.isExcludedFromBackupKey])
    guard check.isExcludedFromBackup == true else { throw ChunkedCopier.Failure.cannotWrite }
  }

  /// The size of every file under [folder], but those under [own].
  static func systemInboxBytes(_ folder: URL, excluding own: URL?) -> Int64 {
    let walker = FileManager.default.enumerator(
      at: folder, includingPropertiesForKeys: [.fileSizeKey, .isRegularFileKey])
    let ownPath = own?.standardizedFileURL.path
    var total: Int64 = 0
    for case let url as URL in walker ?? FileManager.DirectoryEnumerator() {
      if let ownPath, url.standardizedFileURL.path.hasPrefix(ownPath + "/") { continue }
      let values = try? url.resourceValues(forKeys: [.fileSizeKey, .isRegularFileKey])
      if values?.isRegularFile == true { total += Int64(values?.fileSize ?? 0) }
    }
    return total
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

/// A flag one thread sets and another reads: the stager's copy runs on the provider's thread and
/// the task that is cancelled does not.
final class CancelFlag: @unchecked Sendable {
  private let lock = NSLock()
  private var value = false

  func set() {
    lock.lock()
    value = true
    lock.unlock()
  }

  var isSet: Bool {
    lock.lock()
    defer { lock.unlock() }
    return value
  }
}
