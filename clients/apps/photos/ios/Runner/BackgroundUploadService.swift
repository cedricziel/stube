import CryptoKit
import Flutter
import Foundation

extension BackgroundTransferPolicy {
  /// A short word for the three flags, in a session's name: `w` for Wi-Fi only, else the letters of
  /// what is allowed (`c` cellular, `e` expensive, `k` constrained).
  var code: String {
    var letters = ""
    if allowsCellular { letters += "c" }
    if allowsExpensive { letters += "e" }
    if allowsConstrained { letters += "k" }
    return letters.isEmpty ? "w" : letters
  }

  init?(code: String) {
    if code == "w" {
      self = .wifiOnly
      return
    }
    guard !code.isEmpty, code.allSatisfy({ "cek".contains($0) }), Set(code).count == code.count else {
      return nil
    }
    self.init(
      allowsCellular: code.contains("c"), allowsExpensive: code.contains("e"),
      allowsConstrained: code.contains("k"))
  }
}

/// The name of one background session: an account and the network policy its flags were made for. The
/// session's configuration is fixed when it is made, so a policy change is a new session, and the name is
/// all the AppDelegate needs to make the session and find its journal again before any engine exists.
struct UploadSessionName: Hashable {
  /// The account key as a file-safe name (no `.`).
  let account: String
  let policy: BackgroundTransferPolicy

  /// The longest account part kept as it is; a key whose file-safe form is longer (a URL with slashes
  /// and bars grows threefold) is replaced by a hash, so the folder name stays far below 255 bytes.
  static let longestAccountPart = 64

  /// The account part of a session name for the account key [key] as Dart knows it: the file-safe form of
  /// the key, or `~` and a hash of it when that is too long. `~` is never in a file-safe form.
  static func accountPart(_ key: String) -> String {
    let safe = BackgroundJournal.safeName(key)
    if safe.count <= longestAccountPart { return safe }
    let digest = SHA256.hash(data: Data(key.utf8)).map { String(format: "%02x", $0) }.joined()
    return "~" + digest.prefix(40)
  }

  init(accountKey: String, policy: BackgroundTransferPolicy) {
    account = Self.accountPart(accountKey)
    self.policy = policy
  }

  init?(identifier: String) {
    let prefix = BackgroundTaskIdentifiers.uploadSessionPrefix
    guard identifier.hasPrefix(prefix) else { return nil }
    let rest = identifier.dropFirst(prefix.count)
    guard let dot = rest.lastIndex(of: "."),
      let policy = BackgroundTransferPolicy(code: String(rest[rest.index(after: dot)...]))
    else { return nil }
    let account = String(rest[..<dot])
    guard !account.isEmpty, !account.contains("."), BackgroundJournal.isPlainFileName(account) else {
      return nil
    }
    self.account = account
    self.policy = policy
  }

  var identifier: String {
    BackgroundTaskIdentifiers.uploadSessionPrefix + account + "." + policy.code
  }
}

/// How much may be handed to the system at once per account: the chunk files are a second copy of the
/// photos on the phone. One chunk per upload at a time (the offset demands it), many uploads together,
/// up to these bounds, whichever comes first.
struct BackgroundUploadLimits: Equatable {
  var maxChunks = 40
  var maxBytes: Int64 = 256 << 20
}

/// One chunk of the journals as Dart sees it.
struct BackgroundChunkState {
  var session: String
  var chunk: BackgroundChunk
  var running: Bool
  var result: BackgroundResult?
}

enum BackgroundUploadError: Error, Equatable {
  /// The account is at its limit of chunks or bytes: ask again after some were acknowledged.
  case busy
  case invalid
}

/// Completes iOS's handler for an upload wake once the session has delivered its events and Dart has
/// recorded them, or at once when Dart could not ([force]); if the events never come, [fallback]
/// seconds after Dart is done.
final class WakeGate {
  private let completion: () -> Void
  private let after: (TimeInterval, @escaping () -> Void) -> Void
  private let fallback: TimeInterval
  private var events = false
  private var dart = false
  private var finished = false

  init(
    fallback: TimeInterval = 5, after: @escaping (TimeInterval, @escaping () -> Void) -> Void,
    completion: @escaping () -> Void
  ) {
    self.fallback = fallback
    self.after = after
    self.completion = completion
  }

  func eventsDelivered() {
    events = true
    check()
  }

  func dartDone() {
    dart = true
    check()
    if !finished { after(fallback) { [weak self] in self?.force() } }
  }

  func force() {
    guard !finished else { return }
    finished = true
    completion()
  }

  private func check() { if events && dart { force() } }
}

/// The app's background uploads, per account and network policy: one `BackgroundUploader` (a session
/// and a journal in its own folder) for each session name. Dart hands chunks to it and reads the
/// results; it never reads into them. It also ends everything of an account when the account goes.
final class BackgroundUploadService {
  static let shared = BackgroundUploadService(
    root: (try? FileManager.default.url(
      for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true))?
      .appendingPathComponent("background-uploads", isDirectory: true)
      ?? FileManager.default.temporaryDirectory.appendingPathComponent("background-uploads"))

  private let root: URL
  /// The folder of all journals, so a test can make a second service over it, as after a restart.
  var rootForTests: URL { root }
  private let limits: BackgroundUploadLimits
  /// Whether the sessions are left to the system's discretion (`isDiscretionary`). Off: the flags of the
  /// session already keep the transfer on the person's network policy, and a discretionary session did not
  /// send on the simulator. Whether iOS treats a transfer started from the background as discretionary
  /// by itself is not in the SDK headers and is unproven.
  private let discretionary: Bool
  /// Sessions that were ended and have not yet said so: no session with their identifier may be made.
  private var ending: Set<String> = []
  private let after: (TimeInterval, @escaping () -> Void) -> Void
  private let lock = NSLock()
  private var uploaders: [String: BackgroundUploader] = [:]
  /// Held for each step that changes a chunk's journal entry, file or task: submit, resubmit, and the
  /// last step of a drop or a move (looking at the chunk again and deleting it). Never held across an
  /// await, so a decision made on an earlier look is checked again, with the same lock that submit and
  /// resubmit take, right before it is carried out.
  private let chunkLock = NSLock()
  /// For tests: runs after the running tasks were read and before a drop or move is decided, where a
  /// resubmit can come in.
  var afterTaskListForTests: (() async -> Void)?

  init(
    root: URL, limits: BackgroundUploadLimits = BackgroundUploadLimits(), discretionary: Bool = false,
    after: @escaping (TimeInterval, @escaping () -> Void) -> Void = { delay, work in
      DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
    }
  ) {
    self.root = root
    self.limits = limits
    self.discretionary = discretionary
    self.after = after
  }

  private func folder(_ name: UploadSessionName) -> URL {
    root.appendingPathComponent(name.identifier, isDirectory: true)
  }

  /// The session of [name], made when it is not there yet (this process makes one session object per
  /// identifier). Its journal folder is made too.
  func uploader(_ name: UploadSessionName) throws -> BackgroundUploader {
    lock.lock()
    defer { lock.unlock() }
    if let found = uploaders[name.identifier] { return found }
    // The earlier session of this name is still ending: a new one now would be the same session.
    if ending.contains(name.identifier) { throw BackgroundUploadError.busy }
    try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
    let journal = try BackgroundJournal(directory: folder(name))
    let made = BackgroundUploader(
      configuration: BackgroundUploader.configuration(
        identifier: name.identifier, policy: name.policy, userInitiated: !discretionary),
      journal: journal)
    uploaders[name.identifier] = made
    return made
  }

  /// The names of the sessions that exist for [account] (an account key as Dart knows it): the folders
  /// on disk, which also covers a session of an earlier life of the process.
  func sessions(account key: String) -> [UploadSessionName] {
    sessions(accountPart: UploadSessionName.accountPart(key))
  }

  /// The same for an account part that is already a session name's own.
  private func sessions(accountPart: String) -> [UploadSessionName] {
    allSessions().filter { $0.account == accountPart }
  }

  private func allSessions() -> [UploadSessionName] {
    ((try? FileManager.default.contentsOfDirectory(atPath: root.path)) ?? [])
      .compactMap(UploadSessionName.init(identifier:)).sorted { $0.identifier < $1.identifier }
  }

  /// Where Dart writes the file of a chunk it is about to hand over.
  func chunksDirectory(_ name: UploadSessionName) throws -> URL {
    try uploader(name).journal.chunksDirectory
  }

  /// Hands [chunk] to the session of [name], within the account's limits.
  func submit(_ name: UploadSessionName, chunk: BackgroundChunk, authorization: String) throws {
    chunkLock.lock()
    defer { chunkLock.unlock() }
    let target = try uploader(name)
    guard BackgroundJournal.isPlainFileName(chunk.file),
      FileManager.default.fileExists(atPath: target.journal.chunkFileURL(chunk.file).path)
    else { throw BackgroundUploadError.invalid }
    let held = sessions(accountPart: name.account).flatMap { (try? uploader($0).journal.chunks()) ?? [] }
    let known = held.contains { $0.id == chunk.id }
    if !known
      && (held.count + 1 > limits.maxChunks
        || held.reduce(Int64(0)) { $0 + $1.length } + chunk.length > limits.maxBytes)
    {
      // The caller wrote the file first; nobody else would ever delete it.
      try? FileManager.default.removeItem(at: target.journal.chunkFileURL(chunk.file))
      throw BackgroundUploadError.busy
    }
    try target.submit(chunk, authorization: authorization)
  }

  /// Every chunk of the account, in every session, with whether its task still runs and its result.
  func list(account key: String) async -> [BackgroundChunkState] {
    var states: [BackgroundChunkState] = []
    for name in sessions(account: key) {
      guard let target = try? uploader(name) else { continue }
      let running = await target.runningDescriptions()
      let results = Dictionary(
        target.pendingResults().map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
      for chunk in target.journal.chunks() {
        states.append(
          BackgroundChunkState(
            session: name.identifier, chunk: chunk,
            running: running.contains(BackgroundUploader.description(id: chunk.id, attempt: chunk.attempt)),
            result: results[chunk.id]))
      }
    }
    return states
  }

  /// Drops the chunk [id] of the session [identifier] (journal entry, result and file), unless its
  /// task runs at this moment: the answer is false and nothing is dropped, so a chunk the app listed
  /// as idle and a scheduled run resubmitted since is not deleted from under its task. A chunk that
  /// is already gone counts as dropped.
  @discardableResult
  func acknowledge(session identifier: String, id: String) async -> Bool {
    guard let name = UploadSessionName(identifier: identifier), let target = try? uploader(name) else {
      return true
    }
    guard let seen = snapshot(target, id) else { return true }
    let running = await target.runningDescriptions()
    await afterTaskListForTests?()
    return dropIfIdle(target, id: id, attempt: seen.attempt, running: running)
  }

  /// The journal's chunk [id] as it is when no submit or resubmit is half done: taken under
  /// [chunkLock], which a resubmit holds from recording its attempt to starting its task. A look
  /// taken without it could see the new attempt before its task exists, and the task list read
  /// afterwards would not show it.
  private func snapshot(_ target: BackgroundUploader, _ id: String) -> BackgroundChunk? {
    chunkLock.lock()
    defer { chunkLock.unlock() }
    return target.journal.chunk(id)
  }

  private func snapshot(_ target: BackgroundUploader) -> [BackgroundChunk] {
    chunkLock.lock()
    defer { chunkLock.unlock() }
    return target.journal.chunks()
  }

  /// Drops the chunk [id] if it is still the attempt that was seen and that attempt had no task in
  /// [running]; the look at the journal and the delete are one step under [chunkLock], which resubmit
  /// takes too, so no attempt can start between them. Another attempt (a resubmit since) is not ours
  /// to drop.
  private func dropIfIdle(
    _ target: BackgroundUploader, id: String, attempt: Int, running: Set<String>
  ) -> Bool {
    chunkLock.lock()
    defer { chunkLock.unlock() }
    guard let now = target.journal.chunk(id) else { return true }
    if now.attempt != attempt { return false }
    if running.contains(BackgroundUploader.description(id: id, attempt: now.attempt)) { return false }
    target.acknowledge(id)
    return true
  }

  @discardableResult
  func resubmit(session identifier: String, id: String, authorization: String) -> Bool {
    guard let name = UploadSessionName(identifier: identifier), let target = try? uploader(name) else {
      return false
    }
    chunkLock.lock()
    defer { chunkLock.unlock() }
    return target.resubmit(id: id, authorization: authorization)
  }

  /// Stops every task of [itemKey] in the account's sessions and waits until each has ended and its
  /// result is recorded, for at most [timeout] seconds. False when some still run: the caller must not
  /// write to that upload.
  func quiesce(account key: String, itemKey: String, timeout: TimeInterval) async -> Bool {
    let targets = sessions(account: key).compactMap { try? uploader($0) }
    targets.forEach { $0.cancelItem(itemKey) }
    let deadline = Date().addingTimeInterval(timeout)
    while true {
      var any = false
      for target in targets {
        let running = await target.runningDescriptions()
        let ours = target.journal.chunks().filter { $0.itemKey == itemKey }
        if ours.contains(where: {
          running.contains(BackgroundUploader.description(id: $0.id, attempt: $0.attempt))
        }) { any = true }
      }
      if !any { return true }
      if Date() >= deadline { return false }
      try? await Task.sleep(nanoseconds: 50_000_000)
    }
  }

  /// Ends everything of the account that waits or runs (automatic backup was turned off, or the policy
  /// changed): the tasks are cancelled and, with [drop], their chunks, results and files go too.
  func stopAll(account key: String, drop: Bool, timeout: TimeInterval = 10) async {
    let targets = sessions(account: key).compactMap { try? uploader($0) }
    targets.forEach { $0.cancelEverything() }
    let deadline = Date().addingTimeInterval(timeout)
    while Date() < deadline {
      var any = false
      for target in targets where !(await target.runningDescriptions()).isEmpty { any = true }
      if !any { break }
      try? await Task.sleep(nanoseconds: 50_000_000)
    }
    guard drop else { return }
    for target in targets {
      // A task that did not end within the wait keeps its chunk: dropping it would leave a task
      // that sends a chunk the journal no longer knows.
      // The chunks as they are before the task list is read: an attempt started after it is not
      // in the list and is not to be dropped.
      let seen = snapshot(target)
      let running = await target.runningDescriptions()
      await afterTaskListForTests?()
      for chunk in seen {
        _ = dropIfIdle(target, id: chunk.id, attempt: chunk.attempt, running: running)
      }
    }
  }

  /// Moves the chunk [id] of the session [from] into the session of [to] (its file is renamed; no task
  /// is started). False when it runs, is unknown or its file is gone. Resubmit it there afterwards.
  func move(id: String, from identifier: String, to name: UploadSessionName) async -> Bool {
    guard let source = UploadSessionName(identifier: identifier), source.account == name.account,
      source != name, let origin = try? uploader(source), let target = try? uploader(name),
      let chunk = snapshot(origin, id), BackgroundJournal.isPlainFileName(chunk.file)
    else { return false }
    let running = await origin.runningDescriptions()
    await afterTaskListForTests?()
    return moveIfIdle(chunk, from: origin, to: target, running: running)
  }

  /// The move itself, one step under [chunkLock]: the chunk is looked at again, and a resubmit since
  /// the task list (another attempt) means it has a task now.
  private func moveIfIdle(
    _ chunk: BackgroundChunk, from origin: BackgroundUploader, to target: BackgroundUploader,
    running: Set<String>
  ) -> Bool {
    chunkLock.lock()
    defer { chunkLock.unlock() }
    guard let again = origin.journal.chunk(chunk.id), again.attempt == chunk.attempt else { return false }
    if running.contains(BackgroundUploader.description(id: chunk.id, attempt: chunk.attempt)) { return false }
    let from = origin.journal.chunkFileURL(chunk.file)
    let to = target.journal.chunkFileURL(chunk.file)
    guard FileManager.default.fileExists(atPath: from.path),
      (try? FileManager.default.moveItem(at: from, to: to)) != nil
    else { return false }
    guard (try? target.journal.record(chunk)) != nil else {
      try? FileManager.default.moveItem(at: to, to: from)
      return false
    }
    origin.journal.forget(chunk.id)
    return true
  }

  /// Ends the account's sessions and deletes their journals and chunk files: the account is gone (signed
  /// out, replaced, or its server removed), and no copy of a photo may stay or go up.
  func purge(account key: String) {
    purge(sessions: sessions(account: key))
  }

  /// Purges every account that is not in [keep] (account keys as Dart knows them): the app may have
  /// been killed during a sign-out.
  func retain(accounts keep: [String]) {
    let kept = Set(keep.map(UploadSessionName.accountPart))
    purge(sessions: allSessions().filter { !kept.contains($0.account) })
  }

  private func purge(sessions names: [UploadSessionName]) {
    for name in names {
      // A session of an earlier life of the process is made first, so its tasks can be cancelled.
      let target = try? uploader(name)
      lock.lock()
      uploaders.removeValue(forKey: name.identifier)
      if target != nil { ending.insert(name.identifier) }
      lock.unlock()
      target?.onInvalidated = { [weak self] in
        self?.lock.lock()
        self?.ending.remove(name.identifier)
        self?.lock.unlock()
      }
      target?.invalidate()
      try? FileManager.default.removeItem(at: folder(name))
    }
  }

  /// Deletes chunk files that no journal entry names and that are older than [minAge] seconds: the app
  /// was killed between writing a file and handing it over. A file that is just being written is newer
  /// than that and stays.
  func sweepOrphans(minAge: TimeInterval = 600) {
    let manager = FileManager.default
    for name in allSessions() {
      let journal =
        lock.withLockedValue { uploaders[name.identifier]?.journal }
        ?? (try? BackgroundJournal(directory: folder(name)))
      guard let journal else { continue }
      let referenced = Set(journal.chunks().map(\.file))
      let files = (try? manager.contentsOfDirectory(atPath: journal.chunksDirectory.path)) ?? []
      for file in files where !referenced.contains(file) {
        let url = journal.chunksDirectory.appendingPathComponent(file)
        let modified = (try? manager.attributesOfItem(atPath: url.path)[.modificationDate]) as? Date
        if let modified, Date().timeIntervalSince(modified) >= minAge { try? manager.removeItem(at: url) }
      }
    }
  }

  /// The system woke the app for the session [identifier]. The session is made again here, at once, so
  /// its results are written to the journal whether or not an engine is up; iOS's [completion] is
  /// called once the session has delivered its events and Dart is done, or at the wake's deadline.
  /// A session whose folder is gone (purged) has nothing to deliver: [completion] is called and no wake
  /// is made.
  func wake(identifier: String, completion: @escaping () -> Void) -> UploadEventsWake? {
    guard let name = UploadSessionName(identifier: identifier),
      FileManager.default.fileExists(atPath: folder(name).path),
      let target = try? uploader(name)
    else {
      completion()
      return nil
    }
    let gate = WakeGate(after: after, completion: completion)
    target.backgroundCompletion = { gate.eventsDelivered() }
    return UploadEventsWake(session: identifier) { success in
      if success { gate.dartDone() } else { gate.force() }
    }
  }
}

extension NSLock {
  func withLockedValue<T>(_ body: () -> T) -> T {
    lock()
    defer { unlock() }
    return body()
  }
}

extension BackgroundOutcome {
  /// The outcome in the words Dart reads.
  var wire: [String: Any] {
    switch self {
    case .accepted(let offset):
      var map: [String: Any] = ["kind": "accepted"]
      if let offset { map["offset"] = offset }
      return map
    case .authStale: return ["kind": "authStale"]
    case .refused(let status): return ["kind": "refused", "status": status]
    case .retryLater(let status, let retryAfter):
      var map: [String: Any] = ["kind": "retryLater", "status": status]
      if let retryAfter { map["retryAfter"] = retryAfter }
      return map
    case .network(let code): return ["kind": "network", "code": code]
    case .cancelled: return ["kind": "cancelled"]
    }
  }
}

/// `dev.stube.photos/background_upload`: Dart's way to hand chunks to the system and read what came back.
/// Registered on every engine that may run a backup, as the explicit run stops native tasks before it
/// writes to an upload.
enum BackgroundUploadChannel {
  static let name = "dev.stube.photos/background_upload"

  /// Flutter wants every answer on the main thread; the work of a `Task` ends on another.
  private static func reply(_ result: @escaping FlutterResult, _ value: Any?) {
    DispatchQueue.main.async { result(value) }
  }

  static func register(
    messenger: FlutterBinaryMessenger, service: BackgroundUploadService = .shared
  ) {
    let channel = FlutterMethodChannel(name: name, binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      let args = call.arguments as? [String: Any] ?? [:]
      func policy() -> BackgroundTransferPolicy? {
        guard let map = args["policy"] as? [String: Any] else { return nil }
        return BackgroundTransferPolicy(
          allowsCellular: map["cellular"] as? Bool ?? false,
          allowsExpensive: map["expensive"] as? Bool ?? false,
          allowsConstrained: map["constrained"] as? Bool ?? false)
      }
      func sessionName() -> UploadSessionName? {
        guard let key = args["accountKey"] as? String, let policy = policy() else { return nil }
        return UploadSessionName(accountKey: key, policy: policy)
      }
      let invalid = FlutterError(code: "invalid", message: nil, details: nil)
      switch call.method {
      case "directory":
        guard let name = sessionName() else { return result(invalid) }
        do {
          result(try service.chunksDirectory(name).path)
        } catch BackgroundUploadError.busy {
          result(FlutterError(code: "busy", message: nil, details: nil))
        } catch {
          result(invalid)
        }
      case "submit":
        guard let name = sessionName(), let map = args["chunk"] as? [String: Any],
          let chunk = BackgroundChunk(wire: map), let token = args["authorization"] as? String
        else { return result(invalid) }
        do {
          try service.submit(name, chunk: chunk, authorization: token)
          result(nil)
        } catch BackgroundUploadError.busy {
          result(FlutterError(code: "busy", message: nil, details: nil))
        } catch {
          result(invalid)
        }
      case "list":
        guard let key = args["accountKey"] as? String else { return result(invalid) }
        Task { reply(result, await service.list(account: key).map { $0.wire }) }
      case "acknowledge":
        let session = args["session"] as? String ?? ""
        let id = args["id"] as? String ?? ""
        Task { reply(result, await service.acknowledge(session: session, id: id)) }
      case "resubmit":
        result(
          service.resubmit(
            session: args["session"] as? String ?? "", id: args["id"] as? String ?? "",
            authorization: args["authorization"] as? String ?? ""))
      case "quiesce":
        guard let key = args["accountKey"] as? String, let item = args["itemKey"] as? String else {
          return result(invalid)
        }
        let timeout = args["timeoutSeconds"] as? Double ?? 10
        Task { reply(result, await service.quiesce(account: key, itemKey: item, timeout: timeout)) }
      case "stopAll":
        guard let key = args["accountKey"] as? String else { return result(invalid) }
        let drop = args["drop"] as? Bool ?? false
        Task {
          await service.stopAll(account: key, drop: drop)
          reply(result, nil)
        }
      case "move":
        guard let target = sessionName(), let from = args["session"] as? String,
          let id = args["id"] as? String
        else { return result(invalid) }
        Task { reply(result, await service.move(id: id, from: from, to: target)) }
      case "purge":
        guard let key = args["accountKey"] as? String else { return result(invalid) }
        service.purge(account: key)
        result(nil)
      case "sweep":
        service.sweepOrphans()
        result(nil)
      case "retain":
        service.retain(accounts: args["accountKeys"] as? [String] ?? [])
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }
}

extension BackgroundChunkState {
  var wire: [String: Any] {
    var map: [String: Any] = [
      "session": session, "id": chunk.id, "itemKey": chunk.itemKey, "file": chunk.file,
      "url": chunk.url.absoluteString, "offset": chunk.offset, "length": chunk.length,
      "attempt": chunk.attempt, "running": running,
    ]
    if let result {
      map["result"] = result.outcome.wire
      map["finishedAt"] = Int64(result.finishedAt.timeIntervalSince1970 * 1000)
    }
    return map
  }
}

extension BackgroundChunk {
  /// Reads the chunk Dart sends: `id`, `itemKey`, `file`, `url`, `offset`, `length` and `headers`.
  init?(wire map: [String: Any]) {
    guard let id = map["id"] as? String, let itemKey = map["itemKey"] as? String,
      let file = map["file"] as? String, let text = map["url"] as? String, let url = URL(string: text),
      let offset = (map["offset"] as? NSNumber)?.int64Value,
      let length = (map["length"] as? NSNumber)?.int64Value
    else { return nil }
    self.init(
      id: id, itemKey: itemKey, file: file, url: url, offset: offset, length: length,
      headers: map["headers"] as? [String: String] ?? [:])
  }
}
