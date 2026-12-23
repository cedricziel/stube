import Foundation

/// One append of an upload, as the background session is to send it (mobile-apps D8, amendment
/// A34): a file that holds the bytes from [offset] on, the request to send them in, and nothing
/// that is a secret. The `Authorization` header is given at the moment of [BackgroundUploader.submit]
/// and is never written to the journal.
struct BackgroundChunk: Codable, Equatable {
  /// Names the chunk in the journal and, as the task's description, survives a relaunch.
  var id: String
  /// The ledger's key of the item this chunk belongs to.
  var itemKey: String
  /// The name of the chunk file in the journal's chunk folder ([BackgroundJournal.chunkFileURL]): the
  /// bytes from [offset], as many as the app cut (32 MiB or 8 MiB). A name, never a path: iOS may move
  /// the app's container when it updates the app, and the folder moves with it.
  var file: String
  /// Where to `PATCH`.
  var url: URL
  /// The upload offset of the first byte of the file.
  var offset: Int64
  /// The size of the file.
  var length: Int64
  /// The headers of the request, such as `Upload-Offset`, `Upload-Complete` and `Content-Type`.
  var headers: [String: String]
  /// How often this chunk was sent: the first send is 1, each [BackgroundUploader.resubmit] adds one. A
  /// result of an older attempt is ignored.
  var attempt: Int = 1
}

/// How one append ended, in the words the app decides by. The uploader reads nothing into it:
/// an `accepted` append is not a backed-up photo (D8: the offset is read by a `HEAD` and the Files
/// link is made before the item is done).
enum BackgroundOutcome: Codable, Equatable {
  /// A `2xx`; [offset] is what `Upload-Offset` of the answer said, if it said anything.
  case accepted(offset: Int64?)
  /// A `401`: the access token the task was made with had expired by the time it was sent.
  case authStale
  /// Another `4xx` that retrying the same request does not mend.
  case refused(status: Int)
  /// A `408`, `429` or `5xx`; [retryAfter] is the seconds of `Retry-After`, if it was a number.
  case retryLater(status: Int, retryAfter: Double?)
  /// The transfer failed below HTTP (a `URLError` code).
  case network(code: Int)
  /// The task was cancelled.
  case cancelled

  /// Reads the answer of a task. [status] is nil when no HTTP answer came. A cancel is a cancel. An
  /// answer that came is what the server said, also when the connection broke after it (a server that
  /// answers `401` without reading the body and closes): only a `2xx` that came with an error is not
  /// believed, because the bytes may not all have been taken.
  static func classify(status: Int?, headers: [String: String], error: URLError?) -> BackgroundOutcome {
    if let error, error.code == .cancelled { return .cancelled }
    guard let status else {
      return .network(code: error?.code.rawValue ?? URLError.badServerResponse.rawValue)
    }
    let lower = Dictionary(
      headers.map { ($0.key.lowercased(), $0.value) }, uniquingKeysWith: { first, _ in first })
    switch status {
    case 200..<300:
      if let error { return .network(code: error.code.rawValue) }
      return .accepted(offset: lower["upload-offset"].flatMap { Int64($0) })
    case 401:
      return .authStale
    case 408, 429, 500..<600:
      return .retryLater(status: status, retryAfter: lower["retry-after"].flatMap { Double($0) })
    default:
      return .refused(status: status)
    }
  }
}

/// What the journal keeps of a finished chunk until the app acknowledges it.
struct BackgroundResult: Codable, Equatable {
  var id: String
  var itemKey: String
  var attempt: Int = 1
  var outcome: BackgroundOutcome
  var finishedAt: Date
}

/// What the person's policy lets the session do (D8): the three flags of the session
/// configuration mirror the network policy.
struct BackgroundTransferPolicy: Equatable, Hashable {
  var allowsCellular: Bool
  var allowsExpensive: Bool
  var allowsConstrained: Bool

  /// The default policy: Wi-Fi only.
  static let wifiOnly = BackgroundTransferPolicy(
    allowsCellular: false, allowsExpensive: false, allowsConstrained: false)
}

/// The journal of a background session: one small file per chunk and one per result, and the chunk
/// files themselves, in one folder that is kept out of device backups. It survives a relaunch and an
/// app update that moves the container (it stores no absolute path), and holds nothing secret.
final class BackgroundJournal {
  let directory: URL
  /// Where the chunk files live: the caller writes a chunk here, under the name it gives the chunk.
  let chunksDirectory: URL
  private let manager = FileManager.default
  private let lock = NSLock()

  init(directory: URL) throws {
    self.directory = directory
    self.chunksDirectory = directory.appendingPathComponent("chunks", isDirectory: true)
    try manager.createDirectory(at: chunksDirectory, withIntermediateDirectories: true)
    var url = directory
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try url.setResourceValues(values)
  }

  /// A file name that stays one path component: letters, digits, `-` and `_` are kept and anything
  /// else, a `/` in an asset id or a `.`, is written as `%XX`.
  static func safeName(_ id: String) -> String {
    var allowed = CharacterSet.alphanumerics
    allowed.insert(charactersIn: "-_")
    let encoded = id.addingPercentEncoding(withAllowedCharacters: allowed) ?? ""
    return encoded.isEmpty ? "%00" : encoded
  }

  /// Whether [name] may name a chunk file: one plain component.
  static func isPlainFileName(_ name: String) -> Bool {
    !name.isEmpty && name != "." && name != ".." && !name.contains("/") && !name.contains("\0")
  }

  /// Where the chunk file [name] is. Check [isPlainFileName] first.
  func chunkFileURL(_ name: String) -> URL { chunksDirectory.appendingPathComponent(name) }

  private func chunkURL(_ id: String) -> URL {
    directory.appendingPathComponent("\(Self.safeName(id)).chunk.json")
  }
  private func resultURL(_ id: String) -> URL {
    directory.appendingPathComponent("\(Self.safeName(id)).result.json")
  }

  /// Writes [chunk] before the task exists, so a task the system has is always known here.
  func record(_ chunk: BackgroundChunk) throws {
    guard Self.isPlainFileName(chunk.file) else { throw CocoaError(.fileWriteInvalidFileName) }
    lock.lock()
    defer { lock.unlock() }
    try JSONEncoder().encode(chunk).write(to: chunkURL(chunk.id), options: .atomic)
  }

  func chunk(_ id: String) -> BackgroundChunk? {
    lock.lock()
    defer { lock.unlock() }
    return (try? Data(contentsOf: chunkURL(id))).flatMap { try? JSONDecoder().decode(BackgroundChunk.self, from: $0) }
  }

  /// Every chunk the journal knows, oldest name first.
  func chunks() -> [BackgroundChunk] {
    lock.lock()
    defer { lock.unlock() }
    return ((try? manager.contentsOfDirectory(atPath: directory.path)) ?? [])
      .filter { $0.hasSuffix(".chunk.json") }.sorted()
      .compactMap { name in
        (try? Data(contentsOf: directory.appendingPathComponent(name)))
          .flatMap { try? JSONDecoder().decode(BackgroundChunk.self, from: $0) }
      }
  }

  /// Writes [result]; false when it could not be written (the caller must not say it was).
  @discardableResult
  func save(_ result: BackgroundResult) -> Bool {
    lock.lock()
    defer { lock.unlock() }
    guard let data = try? JSONEncoder().encode(result) else { return false }
    do {
      try data.write(to: resultURL(result.id), options: .atomic)
      return true
    } catch {
      return false
    }
  }

  /// The results nobody has acknowledged yet, oldest first.
  func results() -> [BackgroundResult] {
    lock.lock()
    defer { lock.unlock() }
    let names = (try? manager.contentsOfDirectory(atPath: directory.path)) ?? []
    return names.filter { $0.hasSuffix(".result.json") }
      .compactMap { name in
        (try? Data(contentsOf: directory.appendingPathComponent(name)))
          .flatMap { try? JSONDecoder().decode(BackgroundResult.self, from: $0) }
      }
      .sorted { ($0.finishedAt, $0.id) < ($1.finishedAt, $1.id) }
  }

  /// Drops the result of [id] (a new attempt will write another).
  func dropResult(_ id: String) {
    lock.lock()
    defer { lock.unlock() }
    try? manager.removeItem(at: resultURL(id))
  }

  /// Forgets a chunk and its result but keeps the chunk file: it is being moved to another journal.
  func forget(_ id: String) {
    lock.lock()
    defer { lock.unlock() }
    try? manager.removeItem(at: chunkURL(id))
    try? manager.removeItem(at: resultURL(id))
  }

  /// Forgets a chunk and its result and deletes the chunk file: the app has read the result.
  func acknowledge(_ id: String) {
    lock.lock()
    defer { lock.unlock() }
    if let data = try? Data(contentsOf: chunkURL(id)),
      let chunk = try? JSONDecoder().decode(BackgroundChunk.self, from: data),
      Self.isPlainFileName(chunk.file)
    {
      try? manager.removeItem(at: chunkFileURL(chunk.file))
    }
    try? manager.removeItem(at: chunkURL(id))
    try? manager.removeItem(at: resultURL(id))
  }
}

/// The app's own background `URLSession` for uploads (D8, amendment A34). It sends one chunk per
/// task, writes each task's result to the journal before it tells anyone, and never refreshes a
/// token or decides what a result means: after a `401` the chunk file is still there and the app
/// submits the same chunk again, with a new header, through [resubmit].
final class BackgroundUploader: NSObject, URLSessionTaskDelegate {
  /// The configuration of the real session. [userInitiated] runs are not discretionary: the
  /// person asked for them. A scheduled run lets the system pick the moment.
  static func configuration(
    identifier: String, policy: BackgroundTransferPolicy, userInitiated: Bool
  ) -> URLSessionConfiguration {
    let configuration = URLSessionConfiguration.background(withIdentifier: identifier)
    configuration.allowsCellularAccess = policy.allowsCellular
    configuration.allowsExpensiveNetworkAccess = policy.allowsExpensive
    configuration.allowsConstrainedNetworkAccess = policy.allowsConstrained
    configuration.isDiscretionary = !userInitiated
    configuration.sessionSendsLaunchEvents = true
    configuration.waitsForConnectivity = true
    return configuration
  }

  let journal: BackgroundJournal
  private let onResult: ((BackgroundResult) -> Void)?
  private var session: URLSession!
  private let queue: OperationQueue

  /// The handler iOS gave to `application(_:handleEventsForBackgroundURLSession:completionHandler:)`;
  /// it is called once the session has delivered everything that happened while the app was away.
  var backgroundCompletion: (() -> Void)? {
    get {
      handlerLock.lock()
      defer { handlerLock.unlock() }
      return handler
    }
    set {
      handlerLock.lock()
      // The events may have come before anyone asked for them: they are not lost.
      if eventsCame, let newValue {
        eventsCame = false
        handler = nil
        handlerLock.unlock()
        DispatchQueue.main.async(execute: newValue)
        return
      }
      handler = newValue
      handlerLock.unlock()
    }
  }
  private let handlerLock = NSLock()
  private var handler: (() -> Void)?
  private var eventsCame = false

  /// Events nobody asked for belong to what was sent before: a chunk that is sent now has not
  /// delivered its own yet, so the next wake must not take them for its events.
  private func forgetEarlyEvents() {
    handlerLock.lock()
    eventsCame = false
    handlerLock.unlock()
  }

  /// Called once the session has reported that it is invalid (after [invalidate]): only then may another
  /// session be made with the same identifier.
  var onInvalidated: (() -> Void)?

  /// [onResult] is told of each result after it is in the journal.
  init(
    configuration: URLSessionConfiguration, journal: BackgroundJournal,
    onResult: ((BackgroundResult) -> Void)? = nil
  ) {
    self.journal = journal
    self.onResult = onResult
    self.queue = OperationQueue()
    queue.maxConcurrentOperationCount = 1
    super.init()
    session = URLSession(configuration: configuration, delegate: self, delegateQueue: queue)
  }

  /// For tests: runs in [resubmit] after the new attempt is recorded and before its task starts.
  var betweenRecordAndStartForTests: (() -> Void)?

  /// Hands [chunk] to the session with [authorization] as its `Authorization` header. The chunk is
  /// in the journal before the task starts, and the header is not. The chunk file must already be
  /// in [BackgroundJournal.chunksDirectory].
  func submit(_ chunk: BackgroundChunk, authorization: String) throws {
    var kept = chunk
    kept.headers = chunk.headers.filter { $0.key.lowercased() != "authorization" }
    try journal.record(kept)
    forgetEarlyEvents()
    try start(kept, authorization: authorization)
  }

  /// Sends the journalled chunk [id] again with a new [authorization] as the next attempt, and stops
  /// the task of the old one; false when it is unknown or its file is gone. Its old result is dropped
  /// first: a new one will replace it, and a late word of the old attempt is ignored.
  ///
  /// Only send a chunk again when the server's `HEAD` reports the offset of the chunk itself; any
  /// other offset means the chunk is dropped and a new one is cut.
  @discardableResult
  func resubmit(id: String, authorization: String) -> Bool {
    guard var chunk = journal.chunk(id),
      BackgroundJournal.isPlainFileName(chunk.file),
      FileManager.default.fileExists(atPath: journal.chunkFileURL(chunk.file).path)
    else { return false }
    cancelTasks(description: Self.description(id: id, attempt: chunk.attempt))
    chunk.attempt += 1
    guard (try? journal.record(chunk)) != nil else { return false }
    journal.dropResult(id)
    forgetEarlyEvents()
    betweenRecordAndStartForTests?()
    return (try? start(chunk, authorization: authorization)) != nil
  }

  /// The results of chunks that finished and were not acknowledged, oldest first.
  func pendingResults() -> [BackgroundResult] { journal.results() }

  /// The chunks that have no result and no task in the session: the app was killed between writing
  /// the chunk and starting the task, or a result could not be written. The app starts them again.
  func orphans() async -> [BackgroundChunk] {
    let running = Set(await session.allTasks.compactMap(\.taskDescription))
    let finished = Set(journal.results().map(\.id))
    return journal.chunks().filter {
      !finished.contains($0.id)
        && !running.contains(Self.description(id: $0.id, attempt: $0.attempt))
    }
  }

  /// The descriptions (`id#attempt`) of the tasks the session still has, a cancelled one until its
  /// result is written.
  func runningDescriptions() async -> Set<String> {
    Set(await session.allTasks.compactMap(\.taskDescription))
  }

  /// Cancels the tasks of every chunk of [itemKey]; each ends as `cancelled` and is recorded.
  func cancelItem(_ itemKey: String) {
    for chunk in journal.chunks() where chunk.itemKey == itemKey {
      cancelTasks(description: Self.description(id: chunk.id, attempt: chunk.attempt))
    }
  }

  /// Cancels every task of the session.
  func cancelEverything() {
    session.getAllTasks { $0.forEach { $0.cancel() } }
  }

  /// Ends the session: its tasks are cancelled and no further call may use it.
  func invalidate() { session.invalidateAndCancel() }

  /// The app has read [id]'s result: the journal and the chunk file go.
  func acknowledge(_ id: String) { journal.acknowledge(id) }

  /// Cancels the chunk's task, if it still runs. It ends as `cancelled`.
  func cancel(id: String) {
    guard let chunk = journal.chunk(id) else { return }
    cancelTasks(description: Self.description(id: id, attempt: chunk.attempt))
  }

  static func description(id: String, attempt: Int) -> String { "\(id)#\(attempt)" }

  private static func parse(description: String) -> (id: String, attempt: Int)? {
    guard let hash = description.lastIndex(of: "#"),
      let attempt = Int(description[description.index(after: hash)...])
    else { return nil }
    return (String(description[..<hash]), attempt)
  }

  private func cancelTasks(description: String) {
    session.getAllTasks { tasks in
      tasks.filter { $0.taskDescription == description }.forEach { $0.cancel() }
    }
  }

  private func start(_ chunk: BackgroundChunk, authorization: String) throws {
    guard BackgroundJournal.isPlainFileName(chunk.file) else {
      throw CocoaError(.fileWriteInvalidFileName)
    }
    var request = URLRequest(url: chunk.url)
    request.httpMethod = "PATCH"
    for (name, value) in chunk.headers where name.lowercased() != "authorization" {
      request.setValue(value, forHTTPHeaderField: name)
    }
    request.setValue(authorization, forHTTPHeaderField: "Authorization")
    let task = session.uploadTask(with: request, fromFile: journal.chunkFileURL(chunk.file))
    task.taskDescription = Self.description(id: chunk.id, attempt: chunk.attempt)
    task.resume()
  }

  /// Records how the task described by [description] ended. A word of an older attempt is ignored,
  /// and [onResult] is told only of a result that is in the journal.
  func finish(description: String, status: Int?, headers: [String: String], error: URLError?) {
    guard let parsed = Self.parse(description: description),
      let chunk = journal.chunk(parsed.id), chunk.attempt == parsed.attempt
    else { return }
    let result = BackgroundResult(
      id: chunk.id, itemKey: chunk.itemKey, attempt: chunk.attempt,
      outcome: BackgroundOutcome.classify(status: status, headers: headers, error: error),
      finishedAt: Date())
    guard journal.save(result) else { return }
    onResult?(result)
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    guard let description = task.taskDescription else { return }
    let http = task.response as? HTTPURLResponse
    var headers: [String: String] = [:]
    for (key, value) in http?.allHeaderFields ?? [:] {
      if let key = key as? String, let value = value as? String { headers[key] = value }
    }
    finish(description: description, status: http?.statusCode, headers: headers, error: error as? URLError)
  }

  func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) { eventsDelivered() }

  /// The session has delivered what happened while the app was away: iOS's handler is called, now or as
  /// soon as there is one.
  func eventsDelivered() {
    handlerLock.lock()
    let completion = handler
    handler = nil
    if completion == nil { eventsCame = true }
    handlerLock.unlock()
    if let completion { DispatchQueue.main.async(execute: completion) }
  }

  func urlSession(_ session: URLSession, didBecomeInvalidWithError error: Error?) {
    DispatchQueue.main.async { [weak self] in self?.onInvalidated?() }
  }
}
