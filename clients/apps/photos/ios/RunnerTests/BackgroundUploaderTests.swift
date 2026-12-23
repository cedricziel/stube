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
  private(set) var port: UInt16 = 0

  init(answer: @escaping (Seen) -> (status: Int, headers: [String: String])) throws {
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
        if let request = Self.parse(buffer) {
          self.lock.lock()
          self.seen.append(request)
          self.lock.unlock()
          let reply = self.answer(request)
          var text = "HTTP/1.1 \(reply.status) X\r\nContent-Length: 0\r\nConnection: close\r\n"
          for (key, value) in reply.headers { text += "\(key): \(value)\r\n" }
          text += "\r\n"
          connection.send(content: Data(text.utf8), completion: .contentProcessed { _ in connection.cancel() })
        } else if done || error != nil {
          connection.cancel()
        } else {
          read()
        }
      }
    }
    read()
  }

  /// The request in [buffer] once its headers and the whole body are there.
  static func parse(_ buffer: Data) -> Seen? {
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
    guard body.count >= length else { return nil }
    return Seen(
      method: String(first.split(separator: " ").first ?? ""), headers: headers,
      body: Data(body.prefix(length)))
  }
}

struct BackgroundUploaderTests {
  private func journalDirectory() -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent("journal-\(UUID().uuidString)")
  }

  private func chunkFile(_ bytes: [UInt8]) throws -> String {
    let url = FileManager.default.temporaryDirectory.appendingPathComponent("chunk-\(UUID().uuidString)")
    try Data(bytes).write(to: url)
    return url.path
  }

  private func chunk(file: String, url: URL, offset: Int64, length: Int64) -> BackgroundChunk {
    BackgroundChunk(
      id: UUID().uuidString, itemKey: "item-1", file: file, url: url, offset: offset, length: length,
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
  private func result(_ id: String, from uploader: BackgroundUploader) async throws -> BackgroundResult {
    for _ in 0..<600 {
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
    let file = try chunkFile(bytes)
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
    let file = try chunkFile(bytes)
    let sent = chunk(file: file, url: server.url, offset: 0, length: 2048)

    try uploader.submit(sent, authorization: "Bearer old")
    #expect(try await result(sent.id, from: uploader).outcome == .authStale)
    #expect(FileManager.default.fileExists(atPath: file), "the chunk file is still there")
    #expect(journal.chunk(sent.id) != nil, "and the journal still knows the chunk")

    #expect(uploader.resubmit(id: sent.id, authorization: "Bearer fresh"))
    #expect(try await result(sent.id, from: uploader).outcome == .accepted(offset: 2048))
    #expect(server.requests.map { $0.headers["authorization"] } == ["Bearer old", "Bearer fresh"])
    #expect(server.requests.map(\.body) == [Data(bytes), Data(bytes)])

    uploader.acknowledge(sent.id)
    #expect(!FileManager.default.fileExists(atPath: file), "acknowledging deletes the chunk file")
    #expect(uploader.pendingResults().isEmpty)
  }

  @Test func theJournalNeverHoldsTheToken() async throws {
    let server = try LoopbackServer { _ in (204, [:]) }
    try await server.start()
    defer { server.stop() }
    let directory = journalDirectory()
    let journal = try BackgroundJournal(directory: directory)
    let uploader = backgroundUploader(journal: journal)
    let sent = chunk(file: try chunkFile([1, 2, 3]), url: server.url, offset: 0, length: 3)
    try uploader.submit(sent, authorization: "Bearer secret-token")
    _ = try await result(sent.id, from: uploader)

    for name in try FileManager.default.contentsOfDirectory(atPath: directory.path) {
      let text = try String(contentsOf: directory.appendingPathComponent(name))
      #expect(!text.contains("secret-token") && !text.contains("must-not-be-kept"), "\(name)")
    }
  }

  // MARK: a relaunch

  @Test func aRelaunchReadsTheJournalBeforeAnythingElse() async throws {
    let server = try LoopbackServer { _ in (204, ["Upload-Offset": "3"]) }
    try await server.start()
    defer { server.stop() }
    let directory = journalDirectory()
    let first = backgroundUploader(journal: try BackgroundJournal(directory: directory))
    let sent = chunk(file: try chunkFile([1, 2, 3]), url: server.url, offset: 0, length: 3)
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
    let sent = chunk(
      file: "/nonexistent/chunk", url: URL(string: "http://127.0.0.1:9/x")!, offset: 0, length: 1)
    try journal.record(sent)
    #expect(uploader.resubmit(id: sent.id, authorization: "Bearer x") == false)
    #expect(uploader.resubmit(id: "unknown", authorization: "Bearer x") == false)
  }
}
