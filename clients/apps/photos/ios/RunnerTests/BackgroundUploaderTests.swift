import Foundation
import Network
import Testing

@testable import Runner

/// A one-request-at-a-time HTTP server on the loopback interface, so a real background session has
/// somewhere to send a chunk. ATS does not apply to an IP address.
final class LoopbackServer {
  struct Seen {
    var method: String
    var headers: [String: String]
    var body: Data
  }

  private let listener: NWListener
  private let queue = DispatchQueue(label: "loopback")
  private let lock = NSLock()
  private var seen: [Seen] = []
  private let answer: (Seen) -> (status: Int, headers: [String: String])
  /// Answers as soon as the headers are in and closes, whatever has been sent of the body.
  private let early: Bool
  private(set) var port: UInt16 = 0

  init(early: Bool = false, answer: @escaping (Seen) -> (status: Int, headers: [String: String])) throws {
    self.early = early
    self.answer = answer
    listener = try NWListener(using: .tcp, on: .any)
  }

  func start() async throws {
    listener.newConnectionHandler = { [weak self] connection in self?.serve(connection) }
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
      var resumed = false
      listener.stateUpdateHandler = { [weak self] state in
        guard let self, !resumed else { return }
        switch state {
        case .ready:
          resumed = true
          self.port = self.listener.port?.rawValue ?? 0
          continuation.resume()
        case .failed(let error):
          resumed = true
          continuation.resume(throwing: error)
        default: break
        }
      }
      listener.start(queue: queue)
    }
  }

  func stop() { listener.cancel() }

  var requests: [Seen] {
    lock.lock()
    defer { lock.unlock() }
    return seen
  }

  var url: URL { URL(string: "http://127.0.0.1:\(port)/uploads/1")! }

  private func serve(_ connection: NWConnection) {
    connection.start(queue: queue)
    var buffer = Data()
    func read() {
      connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 16) { [weak self] data, _, done, error in
        guard let self else { return }
        if let data { buffer.append(data) }
        if let request = Self.parse(buffer, early: self.early) {
          self.lock.lock()
          self.seen.append(request)
          self.lock.unlock()
          let reply = self.answer(request)
          var text = "HTTP/1.1 \(reply.status) X\r\nContent-Length: 0\r\nConnection: close\r\n"
          for (key, value) in reply.headers { text += "\(key): \(value)\r\n" }
          text += "\r\n"
          connection.send(
            content: Data(text.utf8),
            completion: .contentProcessed { _ in
              // A server that closes with the rest of the body unread makes the system reset the
              // connection, which can throw the answer away before the client has read it (the task
              // then retries for as long as the system likes). Read and drop what is left, as a
              // server does that closes properly, and close when the client has finished or gave up.
              if self.early { self.drain(connection, until: Date().addingTimeInterval(5)) } else { connection.cancel() }
            })
        } else if done || error != nil {
          connection.cancel()
        } else {
          read()
        }
      }
    }
    read()
  }

  private func drain(_ connection: NWConnection, until deadline: Date) {
    connection.receive(minimumIncompleteLength: 1, maximumLength: 1 << 20) { [weak self] _, _, done, error in
      if done || error != nil || Date() >= deadline {
        connection.cancel()
      } else {
        self?.drain(connection, until: deadline)
      }
    }
  }

  /// The request in [buffer] once its headers and the whole body are there.
  static func parse(_ buffer: Data, early: Bool = false) -> Seen? {
    guard let end = buffer.range(of: Data("\r\n\r\n".utf8)) else { return nil }
    let head = String(decoding: buffer[..<end.lowerBound], as: UTF8.self).components(separatedBy: "\r\n")
    guard let first = head.first else { return nil }
    var headers: [String: String] = [:]
    for line in head.dropFirst() {
      if let colon = line.firstIndex(of: ":") {
        headers[line[..<colon].lowercased()] = line[line.index(after: colon)...].trimmingCharacters(in: .whitespaces)
      }
    }
    let length = headers["content-length"].flatMap { Int($0) } ?? 0
    let body = buffer[end.upperBound...]
    guard early || body.count >= length else { return nil }
    return Seen(
      method: String(first.split(separator: " ").first ?? ""), headers: headers,
      body: Data(body.prefix(length)))
  }
}

struct BackgroundUploaderTests {
  private func journalDirectory() -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent("journal-\(UUID().uuidString)")
  }

  /// Writes [bytes] into the journal's chunk folder and returns the file's name.
  private func chunkFile(_ bytes: [UInt8], in journal: BackgroundJournal) throws -> String {
    let name = "chunk-\(UUID().uuidString)"
    try Data(bytes).write(to: journal.chunkFileURL(name))
    return name
  }

  private func chunk(
    id: String = UUID().uuidString, file: String, url: URL, offset: Int64, length: Int64
  ) -> BackgroundChunk {
    BackgroundChunk(
      id: id, itemKey: "item-1", file: file, url: url, offset: offset, length: length,
      headers: [
        "Upload-Offset": "\(offset)", "Upload-Complete": "?0",
        "Content-Type": "application/partial-upload", "Authorization": "Bearer must-not-be-kept",
      ])
  }

  private func backgroundUploader(
    journal: BackgroundJournal, policy: BackgroundTransferPolicy = .wifiOnly
  ) -> BackgroundUploader {
    BackgroundUploader(
      configuration: BackgroundUploader.configuration(
        identifier: "dev.stube.photos.tests.\(UUID().uuidString)", policy: policy, userInitiated: true),
      journal: journal)
  }

  /// Polls the journal for the result of [id]: a background session answers on its own schedule.
  /// Waits up to 360 s: other tests' background transfers can go first, so on a loaded Mac this one
  /// may start minutes late.
  private func result(_ id: String, from uploader: BackgroundUploader) async throws -> BackgroundResult {
    for _ in 0..<7200 {
      if let found = uploader.pendingResults().first(where: { $0.id == id }) { return found }
      try await Task.sleep(nanoseconds: 50_000_000)
    }
    throw URLError(.timedOut)
  }

  // MARK: configuration

  @Test func sessionFlagsMirrorThePolicy() {
    let wifi = BackgroundUploader.configuration(
      identifier: "a", policy: .wifiOnly, userInitiated: false)
    #expect(wifi.allowsCellularAccess == false)
    #expect(wifi.allowsExpensiveNetworkAccess == false)
    #expect(wifi.allowsConstrainedNetworkAccess == false)
    #expect(wifi.isDiscretionary == true)
    #expect(wifi.sessionSendsLaunchEvents == true)
    #expect(wifi.identifier == "a")

    let cellular = BackgroundUploader.configuration(
      identifier: "b",
      policy: BackgroundTransferPolicy(allowsCellular: true, allowsExpensive: true, allowsConstrained: false),
      userInitiated: true)
    #expect(cellular.allowsCellularAccess == true)
    #expect(cellular.allowsExpensiveNetworkAccess == true)
    #expect(cellular.allowsConstrainedNetworkAccess == false)
    #expect(cellular.isDiscretionary == false)
  }

  // MARK: outcomes

  @Test func anAnswerIsReadAsTheAppDecidesByIt() {
    func read(_ status: Int?, _ headers: [String: String] = [:], _ error: URLError? = nil) -> BackgroundOutcome {
      BackgroundOutcome.classify(status: status, headers: headers, error: error)
    }
    #expect(read(204, ["upload-offset": "42"]) == .accepted(offset: 42))
    #expect(read(200, ["Upload-Offset": "7"]) == .accepted(offset: 7))
    #expect(read(204) == .accepted(offset: nil))
    // The answer wins over a connection that broke after it (a server that answers early and closes).
    #expect(read(401, [:], URLError(.networkConnectionLost)) == .authStale)
    #expect(read(429, ["Retry-After": "5"], URLError(.networkConnectionLost)) == .retryLater(status: 429, retryAfter: 5))
    #expect(read(413, [:], URLError(.networkConnectionLost)) == .refused(status: 413))
    // A 2xx that came with an error is not read as accepted.
    #expect(read(204, [:], URLError(.networkConnectionLost)) == .network(code: URLError.networkConnectionLost.rawValue))
    // A cancel stays a cancel, whatever answer came before it.
    #expect(read(401, [:], URLError(.cancelled)) == .cancelled)
    #expect(read(401) == .authStale)
    #expect(read(409) == .refused(status: 409))
    #expect(read(413) == .refused(status: 413))
    #expect(read(429, ["Retry-After": "30"]) == .retryLater(status: 429, retryAfter: 30))
    #expect(read(503) == .retryLater(status: 503, retryAfter: nil))
    #expect(read(nil, [:], URLError(.cancelled)) == .cancelled)
    #expect(read(nil, [:], URLError(.notConnectedToInternet)) == .network(code: URLError.notConnectedToInternet.rawValue))
  }

  // MARK: a real background session

  @Test func backgroundPatchUploadSendsUploadOffset() async throws {
    let server = try LoopbackServer { request in
      let offset = Int64(request.headers["upload-offset"] ?? "") ?? 0
      return (204, ["Upload-Offset": "\(offset + Int64(request.body.count))"])
    }
    try await server.start()
    defer { server.stop() }
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = backgroundUploader(journal: journal)
    let bytes = (0..<4096).map { UInt8($0 % 251) }
    let file = try chunkFile(bytes, in: journal)
    let sent = chunk(file: file, url: server.url, offset: 8_388_608, length: Int64(bytes.count))

    try uploader.submit(sent, authorization: "Bearer fresh")
    let finished = try await result(sent.id, from: uploader)

    #expect(finished.outcome == .accepted(offset: 8_388_608 + 4096))
    let request = try #require(server.requests.first)
    #expect(request.method == "PATCH")
    #expect(request.headers["upload-offset"] == "8388608")
    #expect(request.headers["upload-complete"] == "?0")
    #expect(request.headers["content-type"] == "application/partial-upload")
    #expect(request.headers["authorization"] == "Bearer fresh")
    #expect(request.body == Data(bytes))
  }

  @Test func a401KeepsTheChunkAndTheSameChunkGoesAgainWithAFreshToken() async throws {
    let server = try LoopbackServer { request in
      guard request.headers["authorization"] == "Bearer fresh" else { return (401, [:]) }
      return (204, ["Upload-Offset": "\(request.body.count)"])
    }
    try await server.start()
    defer { server.stop() }
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = backgroundUploader(journal: journal)
    let bytes = (0..<2048).map { UInt8($0 % 199) }
    let file = try chunkFile(bytes, in: journal)
    let sent = chunk(file: file, url: server.url, offset: 0, length: 2048)

    try uploader.submit(sent, authorization: "Bearer old")
    #expect(try await result(sent.id, from: uploader).outcome == .authStale)
    #expect(FileManager.default.fileExists(atPath: journal.chunkFileURL(file).path), "the chunk file is still there")
    #expect(journal.chunk(sent.id) != nil, "and the journal still knows the chunk")

    #expect(uploader.resubmit(id: sent.id, authorization: "Bearer fresh"))
    #expect(try await result(sent.id, from: uploader).outcome == .accepted(offset: 2048))
    #expect(server.requests.map { $0.headers["authorization"] } == ["Bearer old", "Bearer fresh"])
    #expect(server.requests.map(\.body) == [Data(bytes), Data(bytes)])

    uploader.acknowledge(sent.id)
    #expect(!FileManager.default.fileExists(atPath: journal.chunkFileURL(file).path), "acknowledging deletes the chunk file")
    #expect(uploader.pendingResults().isEmpty)
  }

  @Test func theJournalNeverHoldsTheToken() async throws {
    let server = try LoopbackServer { _ in (204, [:]) }
    try await server.start()
    defer { server.stop() }
    let directory = journalDirectory()
    let journal = try BackgroundJournal(directory: directory)
    let uploader = backgroundUploader(journal: journal)
    let sent = chunk(file: try chunkFile([1, 2, 3], in: journal), url: server.url, offset: 0, length: 3)
    try uploader.submit(sent, authorization: "Bearer secret-token")
    _ = try await result(sent.id, from: uploader)

    for name in try FileManager.default.contentsOfDirectory(atPath: directory.path)
    where name.hasSuffix(".json") {
      let text = try String(contentsOf: directory.appendingPathComponent(name))
      #expect(!text.contains("secret-token") && !text.contains("must-not-be-kept"), "\(name)")
    }
  }

  @Test func a401AnsweredBeforeTheBodyIsReadIsStillAStaleToken() async throws {
    // The server answers after the headers and closes while 8 MiB are on their way.
    let server = try LoopbackServer(early: true) { _ in (401, [:]) }
    try await server.start()
    defer { server.stop() }
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = backgroundUploader(journal: journal)
    let file = try chunkFile([UInt8](repeating: 7, count: 8 * 1024 * 1024), in: journal)
    let sent = chunk(file: file, url: server.url, offset: 0, length: 8 * 1024 * 1024)

    try uploader.submit(sent, authorization: "Bearer old")

    #expect(try await result(sent.id, from: uploader).outcome == .authStale)
  }

  @Test func aRedirectToAnotherHostDoesNotCarryTheAuthorization() async throws {
    let target = try LoopbackServer { _ in (204, [:]) }
    try await target.start()
    defer { target.stop() }
    // Same machine, another host name: `localhost` is not `127.0.0.1` to the system.
    let elsewhere = "http://localhost:\(target.port)/uploads/1"
    let origin = try LoopbackServer { _ in (307, ["Location": elsewhere]) }
    try await origin.start()
    defer { origin.stop() }
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = backgroundUploader(journal: journal)
    let sent = chunk(file: try chunkFile([1, 2, 3], in: journal), url: origin.url, offset: 0, length: 3)

    try uploader.submit(sent, authorization: "Bearer secret")
    let finished = try await result(sent.id, from: uploader)

    let reached = target.requests
    // Measured on the simulator: the system follows the redirect by itself (the app is not asked), sends
    // the same PATCH and body to the other host, and drops the Authorization header on the way.
    #expect(reached.count == 1, "the redirect was followed")
    #expect(reached.first?.body == Data([1, 2, 3]))
    #expect(reached.allSatisfy { $0.headers["authorization"] == nil }, "\(reached.map(\.headers))")
  }

  // MARK: a relaunch

  @Test func aRelaunchReadsTheJournalBeforeAnythingElse() async throws {
    let server = try LoopbackServer { _ in (204, ["Upload-Offset": "3"]) }
    try await server.start()
    defer { server.stop() }
    let directory = journalDirectory()
    let firstJournal = try BackgroundJournal(directory: directory)
    let first = backgroundUploader(journal: firstJournal)
    let sent = chunk(file: try chunkFile([1, 2, 3], in: firstJournal), url: server.url, offset: 0, length: 3)
    try first.submit(sent, authorization: "Bearer fresh")
    _ = try await result(sent.id, from: first)

    // The app starts again: a new journal and uploader over the same folder, no network.
    let second = BackgroundUploader(
      configuration: .ephemeral, journal: try BackgroundJournal(directory: directory))
    #expect(second.pendingResults().map(\.id) == [sent.id])
    #expect(second.pendingResults().first?.outcome == .accepted(offset: 3))
    #expect(second.pendingResults().first?.itemKey == "item-1")
  }

  @Test func aChunkWhoseFileIsGoneIsNotSentAgain() async throws {
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = BackgroundUploader(configuration: .ephemeral, journal: journal)
    let sent = chunk(file: "missing", url: URL(string: "http://127.0.0.1:9/x")!, offset: 0, length: 1)
    try journal.record(sent)
    #expect(uploader.resubmit(id: sent.id, authorization: "Bearer x") == false)
    #expect(uploader.resubmit(id: "unknown", authorization: "Bearer x") == false)
  }

  // MARK: what a container move, a kill or a late word must not break

  @Test func movingTheWholeFolderKeepsEveryChunkUsable() async throws {
    let server = try LoopbackServer { _ in (204, [:]) }
    try await server.start()
    defer { server.stop() }
    let old = journalDirectory()
    let journal = try BackgroundJournal(directory: old)
    let name = try chunkFile([9, 9, 9], in: journal)
    let sent = chunk(file: name, url: server.url, offset: 0, length: 3)
    try journal.record(sent)

    // An app update moves the container: the same folder, somewhere else.
    let moved = journalDirectory()
    try FileManager.default.moveItem(at: old, to: moved)
    let reopened = try BackgroundJournal(directory: moved)
    let uploader = backgroundUploader(journal: reopened)

    #expect(uploader.resubmit(id: sent.id, authorization: "Bearer fresh"))
    #expect(try await result(sent.id, from: uploader).outcome == .accepted(offset: nil))
    uploader.acknowledge(sent.id)
    #expect(!FileManager.default.fileExists(atPath: reopened.chunkFileURL(name).path))
  }

  @Test func aChunkWithNeitherResultNorTaskIsListed() async throws {
    let server = try LoopbackServer { _ in (204, [:]) }
    try await server.start()
    defer { server.stop() }
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = backgroundUploader(journal: journal)
    let lost = chunk(file: try chunkFile([1], in: journal), url: server.url, offset: 0, length: 1)
    try journal.record(lost)  // killed before the task was made

    #expect(await uploader.orphans().map(\.id) == [lost.id])

    let sent = chunk(file: try chunkFile([2], in: journal), url: server.url, offset: 0, length: 1)
    try uploader.submit(sent, authorization: "Bearer fresh")
    _ = try await result(sent.id, from: uploader)
    #expect(await uploader.orphans().map(\.id) == [lost.id], "a chunk with a result is not an orphan")
  }

  @Test func aResultThatCouldNotBeWrittenIsNotToldAndLeavesTheChunkListed() async throws {
    final class Told { var results: [BackgroundResult] = [] }
    let told = Told()
    let directory = journalDirectory()
    let journal = try BackgroundJournal(directory: directory)
    let uploader = BackgroundUploader(
      configuration: .ephemeral, journal: journal, onResult: { told.results.append($0) })
    let sent = chunk(file: try chunkFile([1], in: journal), url: URL(string: "http://127.0.0.1:9/x")!, offset: 0, length: 1)
    try journal.record(sent)
    // The folder cannot be written to any more.
    try FileManager.default.setAttributes([.posixPermissions: 0o500], ofItemAtPath: directory.path)
    defer { try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path) }

    uploader.finish(
      description: BackgroundUploader.description(id: sent.id, attempt: 1), status: 204, headers: [:], error: nil)

    #expect(told.results.isEmpty)
    #expect(await uploader.orphans().map(\.id) == [sent.id])
  }

  @Test func aLateWordOfAnOlderAttemptIsIgnored() async throws {
    final class Told { var results: [BackgroundResult] = [] }
    let told = Told()
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = BackgroundUploader(
      configuration: .ephemeral, journal: journal, onResult: { told.results.append($0) })
    var sent = chunk(file: try chunkFile([1], in: journal), url: URL(string: "http://127.0.0.1:9/x")!, offset: 0, length: 1)
    sent.attempt = 2
    try journal.record(sent)

    // The first attempt was cancelled when the second began; its word arrives last.
    uploader.finish(
      description: BackgroundUploader.description(id: sent.id, attempt: 2), status: 204,
      headers: ["Upload-Offset": "1"], error: nil)
    uploader.finish(
      description: BackgroundUploader.description(id: sent.id, attempt: 1), status: nil, headers: [:],
      error: URLError(.cancelled))

    #expect(told.results.map(\.outcome) == [.accepted(offset: 1)])
    #expect(uploader.pendingResults().map(\.outcome) == [.accepted(offset: 1)])
    #expect(uploader.pendingResults().first?.attempt == 2)
  }

  @Test func resubmittingMakesTheNextAttempt() async throws {
    let server = try LoopbackServer { _ in (204, [:]) }
    try await server.start()
    defer { server.stop() }
    let journal = try BackgroundJournal(directory: journalDirectory())
    let uploader = backgroundUploader(journal: journal)
    let sent = chunk(file: try chunkFile([1, 2], in: journal), url: server.url, offset: 0, length: 2)
    try uploader.submit(sent, authorization: "Bearer a")
    _ = try await result(sent.id, from: uploader)
    #expect(journal.chunk(sent.id)?.attempt == 1)

    #expect(uploader.resubmit(id: sent.id, authorization: "Bearer b"))
    #expect(journal.chunk(sent.id)?.attempt == 2)
    #expect(try await result(sent.id, from: uploader).attempt == 2)
  }

  @Test func anIdWithASlashOrDotsNeverLeavesTheFolder() async throws {
    let directory = journalDirectory()
    let journal = try BackgroundJournal(directory: directory)
    let id = "ph://ABC/L0/001..\u{2f}../x"
    let odd = chunk(id: id, file: try chunkFile([1], in: journal), url: URL(string: "http://127.0.0.1:9/x")!, offset: 0, length: 1)
    try journal.record(odd)

    #expect(journal.chunk(id) == odd)
    #expect(journal.chunks().map(\.id) == [id])
    let names = try FileManager.default.contentsOfDirectory(atPath: directory.path)
    #expect(names.allSatisfy { !$0.contains("/") && $0 != ".." })
    journal.acknowledge(id)
    #expect(journal.chunk(id) == nil)

    // A chunk file named like a path is refused.
    for bad in ["../escape", "a/b", "..", ".", ""] {
      var broken = odd
      broken.file = bad
      #expect(throws: (any Error).self) { try journal.record(broken) }
    }
  }
}
