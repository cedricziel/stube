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
  /// The chunk file: the bytes from [offset], at most the server's `max-append-size`.
  var file: String
  /// Where to `PATCH`.
  var url: URL
  /// The upload offset of the first byte of the file.
  var offset: Int64
  /// The size of the file.
  var length: Int64
  /// The headers of the request, such as `Upload-Offset`, `Upload-Complete` and `Content-Type`.
  var headers: [String: String]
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

  /// Reads the answer of a task. [status] is nil when no HTTP answer came.
  static func classify(status: Int?, headers: [String: String], error: URLError?) -> BackgroundOutcome {
    if let error {
      return error.code == .cancelled ? .cancelled : .network(code: error.code.rawValue)
    }
    guard let status else { return .network(code: URLError.badServerResponse.rawValue) }
    let lower = Dictionary(uniqueKeysWithValues: headers.map { ($0.key.lowercased(), $0.value) })
    switch status {
    case 200..<300:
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
  var outcome: BackgroundOutcome
  var finishedAt: Date
}

/// What the person's policy lets the session do (D8): the three flags of the session
/// configuration mirror the network policy.
struct BackgroundTransferPolicy: Equatable {
  var allowsCellular: Bool
  var allowsExpensive: Bool
  var allowsConstrained: Bool

  /// The default policy: Wi-Fi only.
  static let wifiOnly = BackgroundTransferPolicy(
    allowsCellular: false, allowsExpensive: false, allowsConstrained: false)
}

/// The journal of a background session: one small file per chunk and one per result, in a folder
/// that is kept out of device backups. It survives a relaunch and holds nothing secret.
final class BackgroundJournal {
  let directory: URL
  private let manager = FileManager.default
  private let lock = NSLock()

  init(directory: URL) throws {
    self.directory = directory
    try manager.createDirectory(at: directory, withIntermediateDirectories: true)
    var url = directory
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try url.setResourceValues(values)
  }

  private func chunkURL(_ id: String) -> URL { directory.appendingPathComponent("\(id).chunk.json") }
  private func resultURL(_ id: String) -> URL { directory.appendingPathComponent("\(id).result.json") }

  /// Writes [chunk] before the task exists, so a task the system has is always known here.
  func record(_ chunk: BackgroundChunk) throws {
    lock.lock()
    defer { lock.unlock() }
    try JSONEncoder().encode(chunk).write(to: chunkURL(chunk.id), options: .atomic)
  }

  func chunk(_ id: String) -> BackgroundChunk? {
    lock.lock()
    defer { lock.unlock() }
    return (try? Data(contentsOf: chunkURL(id))).flatMap { try? JSONDecoder().decode(BackgroundChunk.self, from: $0) }
  }

  func save(_ result: BackgroundResult) {
    lock.lock()
    defer { lock.unlock() }
    guard let data = try? JSONEncoder().encode(result) else { return }
    try? data.write(to: resultURL(result.id), options: .atomic)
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

  /// Forgets a chunk and its result and deletes the chunk file: the app has read the result.
  func acknowledge(_ id: String) {
    lock.lock()
    defer { lock.unlock() }
    if let data = try? Data(contentsOf: chunkURL(id)),
      let chunk = try? JSONDecoder().decode(BackgroundChunk.self, from: data)
    {
      try? manager.removeItem(atPath: chunk.file)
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

  private let journal: BackgroundJournal
  private let onResult: ((BackgroundResult) -> Void)?
  private var session: URLSession!
  private let queue: OperationQueue

  /// The handler iOS gave to `application(_:handleEventsForBackgroundURLSession:completionHandler:)`;
  /// it is called once the session has delivered everything that happened while the app was away.
  var backgroundCompletion: (() -> Void)?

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

  /// Hands [chunk] to the session with [authorization] as its `Authorization` header. The chunk is
  /// in the journal before the task starts.
  func submit(_ chunk: BackgroundChunk, authorization: String) throws {
    var kept = chunk
    kept.headers = chunk.headers.filter { $0.key.lowercased() != "authorization" }
    try journal.record(kept)
    start(kept, authorization: authorization)
  }

  /// Sends the journalled chunk [id] again with a new [authorization]; false when it is unknown or
  /// its file is gone. Its old result is dropped first: a new one will replace it.
  @discardableResult
  func resubmit(id: String, authorization: String) -> Bool {
    guard let chunk = journal.chunk(id), FileManager.default.fileExists(atPath: chunk.file) else {
      return false
    }
    journal.dropResult(id)
    start(chunk, authorization: authorization)
    return true
  }

  /// The results of chunks that finished and were not acknowledged, oldest first.
  func pendingResults() -> [BackgroundResult] { journal.results() }

  /// The app has read [id]'s result: the journal and the chunk file go.
  func acknowledge(_ id: String) { journal.acknowledge(id) }

  /// Cancels the chunk's task, if it still runs. It ends as `cancelled`.
  func cancel(id: String) {
    session.getAllTasks { tasks in
      tasks.filter { $0.taskDescription == id }.forEach { $0.cancel() }
    }
  }

  private func start(_ chunk: BackgroundChunk, authorization: String) {
    var request = URLRequest(url: chunk.url)
    request.httpMethod = "PATCH"
    for (name, value) in chunk.headers where name.lowercased() != "authorization" {
      request.setValue(value, forHTTPHeaderField: name)
    }
    request.setValue(authorization, forHTTPHeaderField: "Authorization")
    let task = session.uploadTask(with: request, fromFile: URL(fileURLWithPath: chunk.file))
    task.taskDescription = chunk.id
    task.resume()
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    guard let id = task.taskDescription, let chunk = journal.chunk(id) else { return }
    let http = task.response as? HTTPURLResponse
    var headers: [String: String] = [:]
    for (key, value) in http?.allHeaderFields ?? [:] {
      if let key = key as? String, let value = value as? String { headers[key] = value }
    }
    let outcome = BackgroundOutcome.classify(
      status: http?.statusCode, headers: headers, error: error as? URLError)
    let result = BackgroundResult(
      id: id, itemKey: chunk.itemKey, outcome: outcome, finishedAt: Date())
    journal.save(result)
    onResult?(result)
  }

  func urlSessionDidFinishEvents(forBackgroundURLSession session: URLSession) {
    let completion = backgroundCompletion
    backgroundCompletion = nil
    DispatchQueue.main.async { completion?() }
  }
}

extension BackgroundJournal {
  fileprivate func dropResult(_ id: String) {
    try? FileManager.default.removeItem(at: directory.appendingPathComponent("\(id).result.json"))
  }
}
