import Foundation
import Testing

@testable import Runner

/// Answers requests without a network. Each test has a server of its own, known by its host.
private final class FakeServer: URLProtocol {
  typealias Answer = @Sendable (URLRequest) throws -> (Int, Data)
  private static let lock = NSLock()
  nonisolated(unsafe) private static var servers: [String: Answer] = [:]

  static func start(_ answer: @escaping Answer) -> String {
    let host = UUID().uuidString.lowercased() + ".example"
    lock.withLock { servers[host] = answer }
    return "https://" + host
  }

  static var session: URLSession {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [FakeServer.self]
    return URLSession(configuration: config)
  }

  override class func canInit(with request: URLRequest) -> Bool { true }
  override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
  override func stopLoading() {}
  override func startLoading() {
    do {
      let answer = Self.lock.withLock { Self.servers[request.url!.host!]! }
      let (status, data) = try answer(request)
      let response = HTTPURLResponse(
        url: request.url!, statusCode: status, httpVersion: nil, headerFields: nil)!
      client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
      client?.urlProtocol(self, didLoad: data)
      client?.urlProtocolDidFinishLoading(self)
    } catch {
      client?.urlProtocol(self, didFailWithError: error)
    }
  }
}

/// An example that Hub's `watch_*_test.dart` read too.
struct Example {
  let fields: [String: Any]
  let answers: [String: Data]

  init(_ name: String = "shared-list") throws {
    let file = URL(filePath: #filePath).deletingLastPathComponent()
      .appending(path: "../../../../fixtures/watch/\(name).json").standardizedFileURL
    fields = try #require(
      try JSONSerialization.jsonObject(with: Data(contentsOf: file)) as? [String: Any])
    answers = try #require(fields["answers"] as? [String: Any])
      .mapValues { try JSONSerialization.data(withJSONObject: $0) }
  }

  var page: NSDictionary { fields["page"] as! NSDictionary }

  func now() throws -> Date { try Date(fields["now"] as! String, strategy: .iso8601) }
  var zone: TimeZone { TimeZone(identifier: fields["zone"] as! String)! }

  func today() throws -> Date {
    try Date(
      fields["today"] as! String,
      strategy: Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
  }

  static func asked(_ request: URLRequest) -> String {
    let parts = URLComponents(url: request.url!, resolvingAgainstBaseURL: false)!
    let query = (parts.queryItems ?? []).map { "\($0.name)=\($0.value ?? "")" }.sorted()
    return parts.path + (query.isEmpty ? "" : "?" + query.joined(separator: "&"))
  }

  /// Lists that work without the iPhone, from a server that answers as the example says.
  func lists(
    _ store: WatchMemory = WatchMemory(), _ tokens: WatchTokens = WatchTokens(["r0"]),
    _ change: @escaping @Sendable (URLRequest) throws -> (Int, Data)? = { _ in nil }
  ) throws -> DirectLists {
    let answer: FakeServer.Answer = { [answers] request in
      if let other = try change(request) { return other }
      return answers[Self.asked(request)].map { (200, $0) } ?? (404, Data())
    }
    let server = FakeServer.start(answer)
    try store.save(
      StoredWatchSignIn(
        server: server, household: "home", name: "Home", account: "me", refreshToken: "r0"))
    return DirectLists(
      signIn: WatchSignIn(
        store: store, session: FakeServer.session, now: { tokens.now },
        send: { [answer] in
          guard $0.url!.path.hasPrefix("/api") else { return try await tokens.send($0) }
          let (status, data) = try answer($0)
          return (data, status)
        }))
  }
}

private func fields(_ answer: DirectLists.Answer) -> [String: Any]? {
  if case .reply(let fields) = answer { fields } else { nil }
}

struct DirectListsTests {
  @Test func phoneOffReadsList() async throws {
    let example = try Example()
    let now = try example.today()
    let read = try await example.lists().read(nil, at: now)
    var page = try #require(fields(read))
    var reader = Shopping()
    let request = reader.begin(direct: true)
    reader.receive(page, for: request, at: now)
    #expect(reader.page?.name == "Market")
    #expect(reader.face?.count == 1)

    #expect(page.removeValue(forKey: "status") as? String == "ok")
    #expect(page.removeValue(forKey: "context") != nil)
    let member = try #require(page.removeValue(forKey: "member") as? [String: String])
    #expect(member["household"] == "home" && member["account"] == "me")
    #expect(member["server"]?.hasPrefix("https://") == true)
    #expect(page as NSDictionary == example.page)

    // The phone stays away: the list stays, and nothing goes through the phone.
    let item = try #require(reader.page?.remaining.first)
    reader.losePhone()
    #expect(reader.page?.name == "Market")
    #expect(reader.message == nil)
    let tap = reader.toggle(item, list: "market")
    #expect(tap == nil)
    reader.draft = "Bread"
    #expect(reader.confirmAdd(list: "market") == nil)
  }

  @Test func privateListStaysAway() async throws {
    let example = try Example()
    let lists = try example.lists()
    for id in ["secret", "club", "unknown"] {
      #expect(fields(await lists.read(id, at: .now)) as? [String: String] == ["status": "denied"])
    }
    let garden = try example.lists { request in
      request.url!.query?.contains("garden") == true ? (200, Data(#"{"items":[]}"#.utf8)) : nil
    }
    let page = try #require(fields(await garden.read("garden", at: .now)))
    #expect(!"\(page)".contains("Surprise"))
    #expect(page["selected"] as? String == "garden")
  }

  @Test(arguments: [(403, "denied"), (404, "denied"), (500, "unavailable"), (503, "unavailable")])
  func refusalStaysRefused(status: Int, says: String) async throws {
    for part in ["lists", "shopping", "chores"] {
      let lists = try Example().lists { request in
        request.url!.path.hasSuffix(part) ? (status, Data()) : nil
      }
      let reply = try #require(fields(await lists.read(nil, at: .now)))
      #expect(reply as? [String: String] == ["status": says])
      var reader = Shopping()
      reader.receive(ShoppingTests().response, for: reader.begin(), at: .now)
      reader.receive(reply, for: reader.begin(direct: true), at: .now)
      #expect(reader.page == nil)
      #expect(reader.pageForList("l") == nil)
      #expect(reader.face == nil)
    }
  }

  @Test(arguments: [URLError.Code.timedOut, .cannotConnectToHost, .notConnectedToInternet])
  func unreachableServerUsesPhone(code: URLError.Code) async throws {
    let store = WatchMemory()
    let lists = try Example().lists(store) { _ in throw URLError(code) }
    guard case .phone = await lists.read(nil, at: .now) else {
      Issue.record("The server cannot be reached")
      return
    }
    #expect(store.token == "r1")

    let tokens = WatchTokens(["r0"])
    tokens.next(.noConnection)
    guard case .phone = try await Example().lists(store, tokens).read(nil, at: .now) else {
      Issue.record("The token endpoint cannot be reached")
      return
    }
  }

  @Test func refusedAccessIsRenewedOnce() async throws {
    let store = WatchMemory()
    let renewed = try Example().lists(store, WatchTokens(["r0"])) { request in
      request.value(forHTTPHeaderField: "Authorization") == "Bearer a1" ? (401, Data()) : nil
    }
    #expect(fields(await renewed.read(nil, at: .now))?["status"] as? String == "ok")
    #expect(store.token == "r2")

    let tokens = WatchTokens(["r0"])
    let refused = try Example().lists(store, tokens) { _ in (401, Data()) }
    guard case .ended = await refused.read(nil, at: .now) else {
      Issue.record("The sign-in ended")
      return
    }
    #expect(tokens.asked.count == 2)
    #expect(store.token == nil)
  }
}

struct ServerReturnsTests {
  @Test(arguments: [200, 502, nil])
  func asksForTheServerWithoutAToken(status: Int?) async throws {
    let tokens = WatchTokens(["r0"])
    let lists = try Example().lists(WatchMemory(), tokens) { request in
      guard request.url?.path == "/.well-known/stube",
        request.value(forHTTPHeaderField: "Authorization") == nil
      else { return nil }
      guard let status else { throw URLError(.notConnectedToInternet) }
      return (status, Data())
    }
    let back = await lists.signIn.serverAnswers()
    #expect(back == (status == 200))
    #expect(tokens.asked.isEmpty)
  }
}

/// Which way a request takes, and what stays when one of them is gone.
struct WatchWayTests {
  let response = ShoppingTests().response

  private func read(_ reader: inout Shopping, _ value: [String: Any], direct: Bool) {
    var value = value
    if direct { value["context"] = "server" }
    let request = reader.begin(list: value["selected"] as? String, direct: direct)
    reader.receive(value, for: request, at: .now)
  }

  @Test func withoutASignInEverythingUsesThePhone() {
    let reader = Shopping()
    for list in [nil, "l", "assigned", "today"] {
      #expect(reader.way(to: list, tapped: false, signedIn: false, serverGone: false) == .phone)
    }
  }

  @Test func theServerComesFirstForSharedLists() {
    var reader = Shopping()
    let way = { (reader: Shopping, list: String?, tapped: Bool, gone: Bool) in
      reader.way(to: list, tapped: tapped, signedIn: true, serverGone: gone)
    }
    #expect(way(reader, nil, false, false) == .server)
    #expect(way(reader, "l", false, false) == .server)
    // The phone answers nothing about a list before it gave its handle.
    #expect(way(reader, nil, false, true) == .phone)
    #expect(way(reader, "today", false, false) == .server)
    #expect(way(reader, "today", false, true) == .phone)
    #expect(way(reader, "assigned", false, false) == .server)
    #expect(way(reader, "assigned", true, false) == .server)
    #expect(way(reader, "assigned", true, true) == .meeting)
    #expect(way(reader, "l", false, true) == .meeting)
    #expect(way(reader, "l", true, true) == .meeting)
    #expect(way(reader, "l", true, false) == .server)
    read(&reader, response, direct: true)
    #expect(way(reader, nil, false, true) == .meeting)
    let met = reader.meet(response)
    #expect(met)
    #expect(way(reader, "l", true, true) == .phone)
    #expect(way(reader, "assigned", false, true) == .phone)
    let refused = reader.meet(["status": "signedOut"])
    #expect(!refused)
  }

  @Test func thePhoneTakesATapOnAServerPage() throws {
    var reader = Shopping()
    read(&reader, response, direct: true)
    _ = reader.meet(response)
    let item = try #require(reader.page?.items.first)
    let tap = reader.toggle(item, list: "l")
    let change = try #require(tap)
    #expect(change.arguments["context"] == "session")
    #expect(change.arguments["revision"] == "2")
    #expect(!change.direct)
    reader.receive(response, for: change, at: .now)
    #expect(reader.page?.context == "session")
    // Both ways may follow each other.
    read(&reader, response, direct: true)
    #expect(reader.page != nil)
    #expect(reader.begin().arguments["context"] == "session")
  }

  @Test func withoutThePhoneItsPagesStay() {
    var reader = Shopping()
    read(&reader, response, direct: true)
    let day: [String: Any] = [
      "context": "session", "household": "Home", "status": "ok", "selected": "today",
      "items": [], "lists": [], "zone": "Europe/Berlin", "calendarAvailable": true, "chores": [],
    ]
    read(&reader, day, direct: false)
    #expect(!reader.phoneAway)
    reader.interrupt(holding: true)
    reader.losePhone()
    #expect(reader.pageForList("today") != nil)
    #expect(reader.pageForList("l") != nil)
    #expect(reader.phoneAway && !reader.holding && !reader.interrupted)
    #expect(!reader.changeNeedsPhone)
    reader.findPhone()
    #expect(!reader.phoneAway)
  }

  @Test func aReadFromTheServerOutlivesThePhone() {
    var reader = Shopping()
    let direct = reader.begin(direct: true)
    #expect(!reader.needsPhone)
    reader.losePhone()
    #expect(reader.isPending(direct))
    let phone = reader.begin()
    #expect(reader.needsPhone)
    reader.losePhone()
    #expect(!reader.isPending(phone))
  }

  @Test func anEndedSignInClearsAndSaysSo() {
    var reader = Shopping()
    read(&reader, response, direct: true)
    reader.endAccess()
    #expect(reader.page == nil && reader.pageForList("l") == nil && reader.face == nil)
    #expect(reader.accessEnded)
    reader.clear()
    read(&reader, response, direct: false)
    #expect(reader.accessEnded && reader.page != nil)
  }
}
