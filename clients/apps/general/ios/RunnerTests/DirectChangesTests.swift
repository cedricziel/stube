import Foundation
import Testing

@testable import Runner

/// The server's side of Market. It does a change once for each key, as Stube does.
final class Market: @unchecked Sendable {
  enum Trouble { case lostReply, lostRequest, unsent, status(Int) }

  private let lock = NSLock()
  private var rows: [[String: Any]] = [["id": "milk", "label": "Milk", "checked": false, "revision": 2]]
  private var done: Set<String> = []
  private var weeks: [String: String] = [:]
  private var troubles: [Trouble] = []
  private var sent: [String] = []
  /// Runs while a change is under way.
  var arrived: @Sendable () -> Void = {}

  /// The key of each change that reached the server.
  var keys: [String] { lock.withLock { sent } }
  var labels: [String] { lock.withLock { rows.map { $0["label"] as! String } } }
  func next(_ trouble: Trouble...) { lock.withLock { troubles = trouble } }
  /// When each weekly task of Market is due. All of them are this member's.
  var due: [String: String] {
    get { lock.withLock { weeks } }
    set { lock.withLock { weeks = newValue } }
  }
  /// Another member ticks it off.
  func tick(_ id: String) { lock.withLock { set(id, true) } }

  private func set(_ id: String, _ checked: Bool) {
    let row = rows.firstIndex { $0["id"] as? String == id }!
    rows[row]["checked"] = checked
    rows[row]["revision"] = rows[row]["revision"] as! Int + 1
  }

  /// Moves the date only if it is the one that was shown, as Stube does.
  private func complete(_ id: String, _ body: [String: Any], _ key: String) throws -> (Int, Data) {
    #expect(body["take_over"] as? Bool == false)
    let day = Date.ISO8601FormatStyle().year().month().day()
    let due = body["due_on"] as! String
    let next = try day.parse(due).addingTimeInterval(7 * 86_400).formatted(day)
    if !done.contains(key) {
      guard weeks[id] ?? due == due else { return (409, Data()) }
      done.insert(key)
      if weeks[id] != nil { weeks[id] = next }
    }
    return (200, Data(#"{"id":"\#(id)","title":"","due_on":"\#(next)"}"#.utf8))
  }

  func answer(_ request: URLRequest) throws -> (Int, Data)? {
    if request.httpMethod == "GET" {
      if !due.isEmpty, request.url!.path.hasSuffix("/chores"), request.url!.query!.contains("market") {
        let rows = due.map { ["id": $0, "title": $0, "due_on": $1, "assignee": "me"] }
        return (200, try JSONSerialization.data(withJSONObject: ["items": rows]))
      }
      guard request.url!.path.hasSuffix("/shopping"), request.url!.query!.contains("market")
      else { return nil }
      return (200, try JSONSerialization.data(withJSONObject: ["items": lock.withLock { rows }]))
    }
    arrived()
    return try lock.withLock {
      let trouble = troubles.isEmpty ? nil : troubles.removeFirst()
      if case .unsent = trouble {
        throw WatchSignIn.Unsent(cause: URLError(.notConnectedToInternet))
      }
      let key = request.value(forHTTPHeaderField: "Idempotency-Key")!
      sent.append(key)
      if case .status(let status) = trouble { return (status, Data()) }
      if case .lostRequest = trouble { throw URLError(.networkConnectionLost) }
      let body = try JSONSerialization.jsonObject(with: request.httpBody!) as! [String: Any]
      let path = request.url!.pathComponents
      if path.last == "complete" {
        let answer = try complete(path[path.count - 2], body, key)
        if case .lostReply = trouble { throw URLError(.networkConnectionLost) }
        return answer
      }
      let id = request.httpMethod == "PUT" ? path[path.count - 2] : "new"
      if done.insert(key).inserted {
        if request.httpMethod == "PUT" {
          set(id, body["checked"] as! Bool)
        } else {
          #expect(body["list_id"] as? String == "market")
          rows.append(["id": "new\(sent.count)", "label": body["label"]!, "checked": false, "revision": 0])
        }
      }
      if case .lostReply = trouble { throw URLError(.networkConnectionLost) }
      return (200, Data(#"{"id":"\#(id)","label":"","checked":true,"revision":1}"#.utf8))
    }
  }
}

/// A Watch with a sign-in of its own that does what `Phone` in `HubWatch.swift` does.
final class DirectWatch {
  let market = Market()
  let store = WatchMemory()
  let tokens = WatchTokens(["r0"])
  let lists: DirectLists
  var shopping = Shopping()
  var ended = false
  /// What went to the phone.
  var phone: [Shopping.Request] = []
  /// What the member looks at.
  private var path = "market"
  private let now: Date?
  private let zone: TimeZone

  convenience init() throws { try self.init(Example(), at: nil, in: .current) }

  init(_ example: Example, at now: Date?, in zone: TimeZone) throws {
    (self.now, self.zone) = (now, zone)
    lists = try example.lists(store, tokens) { [market] in try market.answer($0) }
  }

  var milk: Shopping.Page.Item { get throws { try #require(shopping.page?.items.first) } }

  func read(_ list: String? = nil) async {
    path = list ?? path
    await send(shopping.begin(list: path, direct: true))
  }

  /// Reads the page that the phone would show.
  func readByPhone(_ list: String = "market") async throws {
    path = list
    let request = shopping.begin(list: list)
    guard case .reply(var page) = await lists.read(list, at: now ?? .now, in: zone) else { return }
    page["context"] = "session"
    shopping.receive(page, for: request, at: .now)
  }

  func tick(serverGone: Bool = false) async throws {
    let way = shopping.way(to: "market", tapped: true, signedIn: true, serverGone: serverGone)
    let request = shopping.toggle(try milk, list: "market", way)
    await send(try #require(request), way) { try await self.tick(serverGone: true) }
  }

  func add(_ label: String? = nil, serverGone: Bool = false) async throws {
    if let label { shopping.draft = label }
    let way = shopping.way(to: "market", tapped: true, signedIn: true, serverGone: serverGone)
    let request = shopping.confirmAdd(list: "market", way)
    await send(try #require(request), way) { try await self.add(serverGone: true) }
  }

  /// Completes the weekly task that the page shows first.
  func complete(serverGone: Bool = false) async throws {
    let way = shopping.way(to: path, tapped: true, signedIn: true, serverGone: serverGone)
    let chore = try #require(shopping.page?.weekly.first { $0.list != nil })
    let request = shopping.complete(chore, list: path, way)
    await send(try #require(request), way) { try await self.complete(serverGone: true) }
  }

  private func send(
    _ request: Shopping.Request, _ way: Shopping.Way = .server,
    unsent: () async throws -> Void = {}
  ) async {
    guard way == .server else { return phone.append(request) }
    switch await lists.answer(request, at: now ?? .now, in: zone) {
    case .reply(let fields):
      if shopping.receive(fields, for: request, at: .now) { await read() }
    case .phone:
      shopping.unsent(request)
      try? await unsent()
    case .ended:
      ended = true
      shopping.endAccess()
    }
  }
}

struct DirectChangesTests {
  @Test func tickOffDirectly() async throws {
    let watch = try DirectWatch()
    await watch.read()
    watch.shopping.losePhone()
    try await watch.tick()
    #expect(watch.shopping.page?.completed.map(\.id) == ["milk"])
    #expect(watch.shopping.face?.count == 0)
    #expect(watch.shopping.unconfirmed == nil)
    try await watch.tick()
    #expect(watch.shopping.page?.remaining.map(\.revision) == [4])
    try await watch.add("Bread")
    #expect(watch.shopping.page?.remaining.map(\.label) == ["Milk", "Bread"])
    #expect(Set(watch.market.keys).count == 3)
    #expect(watch.phone.isEmpty)
  }

  /// Also if the first copy of the same request still runs when the second one arrives (409).
  @Test(arguments: [[Market.Trouble.lostReply], [.lostReply, .status(409)], [.status(502)]])
  func lostReplyAddsOnce(troubles: [Market.Trouble]) async throws {
    let watch = try DirectWatch()
    await watch.read()
    for trouble in troubles {
      watch.market.next(trouble)
      try await watch.add(watch.shopping.addition == nil ? "Bread" : nil)
      #expect(watch.shopping.addition?.label == "Bread")
      #expect(!watch.shopping.writing && watch.shopping.message == nil)
    }
    try await watch.add()
    #expect(watch.shopping.addition == nil)
    #expect(watch.market.labels == ["Milk", "Bread"])
    #expect(watch.market.keys.count == troubles.count + 1)
    #expect(Set(watch.market.keys).count == 1)
    #expect(watch.phone.isEmpty)
  }

  @Test func refreshSettlesALostTick() async throws {
    let watch = try DirectWatch()
    await watch.read()
    watch.market.next(.lostReply)
    try await watch.tick()
    #expect(watch.shopping.unconfirmed == nil)
    #expect(watch.shopping.page?.completed.count == 1)
  }

  /// The refresh failed too, so the row still shows the old state.
  @Test func aRetriedTickIsNoConflict() async throws {
    let watch = try DirectWatch()
    await watch.read()
    let tap = watch.shopping.toggle(try watch.milk, list: "market", .server)
    let request = try #require(tap)
    watch.market.next(.lostReply)
    _ = await watch.lists.answer(request, at: .now)
    watch.shopping.receive(["status": "unavailable"], for: request, at: .now)
    #expect(watch.shopping.unconfirmed != nil)
    try await watch.tick()
    #expect(!watch.shopping.conflict)
    #expect(watch.shopping.page?.completed.map(\.revision) == [3])
    #expect(Set(watch.market.keys).count == 1)
  }

  @Test func retryStaysOnItsPath() async throws {
    let watch = try DirectWatch()
    await watch.read()
    watch.market.next(.lostRequest)
    try await watch.add("Bread")
    // The phone comes and goes, and answers a refresh. The server is gone for the next try.
    try await watch.readByPhone()
    watch.shopping.losePhone()
    watch.shopping.findPhone()
    watch.market.next(.unsent)
    try await watch.add(serverGone: true)
    #expect(watch.shopping.addition?.label == "Bread")
    #expect(watch.phone.isEmpty)
    // A failed refresh does not make the Watch forget what it sent.
    let refresh = watch.shopping.begin(list: "market", direct: true)
    watch.shopping.receive(["status": "unavailable"], for: refresh, at: .now)
    try await watch.add()
    #expect(watch.market.labels == ["Milk", "Bread"])
    #expect(Set(watch.market.keys).count == 1)

    // The same for what the phone got first, also when it is gone.
    try await watch.readByPhone()
    try await watch.tick(serverGone: true)
    watch.shopping.interrupt()
    await watch.read()
    #expect(!watch.shopping.changeNeedsPhone)
    watch.shopping.losePhone()
    #expect(watch.shopping.changeNeedsPhone)
    let way = watch.shopping.way(to: "market", tapped: true, signedIn: true, serverGone: false)
    #expect(way == .phone)
    let direct = watch.shopping.toggle(try watch.milk, list: "market", .server)
    #expect(direct == nil)
  }

  @Test func anotherListForgetsALostAdd() async throws {
    let watch = try DirectWatch()
    await watch.read()
    watch.market.next(.lostReply)
    try await watch.add("Bread")
    var garden = ShoppingTests().response
    garden["selected"] = "garden"
    garden["lists"] = [["id": "garden", "name": "Garden"], ["id": "market", "name": "Market"]]
    let other = watch.shopping.begin(list: "garden", direct: true)
    watch.shopping.receive(garden, for: other, at: .now)
    await watch.read()
    let again = watch.shopping.confirmAdd(list: "market", .phone)
    #expect(again == nil)
    #expect(watch.market.labels == ["Milk", "Bread"])
  }

  @Test(arguments: [409, 412, nil])
  func conflictAsksAgain(status: Int?) async throws {
    let watch = try DirectWatch()
    await watch.read()
    if let status { watch.market.next(.status(status)) } else { watch.market.tick("milk") }
    try await watch.tick()
    #expect(watch.shopping.conflict)
    #expect(watch.shopping.unconfirmed == nil)
    #expect(watch.shopping.page?.items.first?.checked == (status == nil))
    // Somebody else's change is seen before anything is sent.
    #expect(watch.market.keys.count == (status == nil ? 0 : 1))
    try await watch.tick()
    #expect(!watch.shopping.conflict)
    #expect(watch.phone.isEmpty)
    #expect(Set(watch.market.keys).count == watch.market.keys.count)
  }

  @Test(arguments: [403, 404], [true, false])
  func deniedChangeChangesNothing(status: Int, adding: Bool) async throws {
    let watch = try DirectWatch()
    await watch.read()
    watch.market.next(.status(status))
    if adding { try await watch.add("Bread") } else { try await watch.tick() }
    #expect(watch.shopping.page == nil)
    #expect(watch.shopping.message == "List unavailable.")
    #expect(watch.shopping.addition == nil && watch.shopping.unconfirmed == nil)
    #expect(watch.market.labels == ["Milk"])
    #expect(watch.phone.isEmpty)
  }

  /// Hub follows the same examples (`watch_shopping_test.dart`).
  @Test func checksAsHubDoes() async throws {
    let changes = try #require(try Example().fields["changes"] as? [[String: Any]])
    for example in changes {
      let watch = try DirectWatch()
      var request = Shopping.Request(context: nil, list: example["list"] as? String, direct: true)
      if let label = example["label"] as? String {
        request.addition = Shopping.Addition(label: label)
      } else {
        request.change = Shopping.Change(
          item: example["item"] as! String, revision: example["revision"] as! Int,
          checked: example["checked"] as! Bool)
      }
      guard case .reply(let reply) = await watch.lists.answer(request, at: .now) else {
        Issue.record("No answer")
        continue
      }
      #expect(reply["status"] as? String == example["status"] as? String, "\(example)")
      #expect(watch.market.keys.isEmpty == (reply["status"] as? String != "ok"), "\(example)")
    }
  }

  @Test(arguments: [nil, Market.Trouble.lostReply, .unsent, .status(401)])
  func turnedOffDuringAChange(trouble: Market.Trouble?) async throws {
    let watch = try DirectWatch()
    await watch.read()
    watch.market.arrived = { [store = watch.store] in try? store.save(nil) }
    if let trouble { watch.market.next(trouble) }
    try await watch.add("Bread")
    #expect(watch.ended)
    #expect(watch.phone.isEmpty)
    #expect(watch.shopping.page == nil && watch.shopping.addition == nil)
  }

  @Test func renewedAccessKeepsTheKey() async throws {
    let watch = try DirectWatch()
    await watch.read()
    watch.market.next(.status(401))
    try await watch.add("Bread")
    #expect(watch.market.labels == ["Milk", "Bread"])
    #expect(watch.market.keys.count == 2 && Set(watch.market.keys).count == 1)
    #expect(watch.tokens.asked.count == 2)
    watch.market.next(.status(401), .status(401))
    try await watch.tick()
    #expect(watch.ended)
    #expect(watch.store.token == nil)
    #expect(watch.phone.isEmpty)
  }

  @Test func unsentChangeMayUseThePhone() async throws {
    for adding in [true, false] {
      let watch = try DirectWatch()
      try await watch.readByPhone()
      watch.market.next(.unsent)
      if adding { try await watch.add("Bread") } else { try await watch.tick() }
      #expect(watch.market.keys.isEmpty)
      #expect(watch.phone.count == 1)
      #expect(watch.phone.first?.arguments["context"] == "session")
      #expect(watch.phone.first?.addition?.label == (adding ? "Bread" : nil))
    }
  }

  @Test func confirmedChangeIsStored() async throws {
    let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString)/list.json")
    defer { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }
    let watch = try DirectWatch()
    watch.shopping = Shopping(StoredList(file: file))
    watch.shopping.belongs(to: try watch.store.read()?.member, at: .now)
    await watch.read()
    try await watch.tick()
    watch.shopping.disconnect(at: .now)
    #expect(watch.shopping.restored)
    #expect(watch.shopping.page?.completed.map(\.id) == ["milk"])
    let tap = watch.shopping.toggle(try watch.milk, list: "market", .server)
    #expect(tap == nil)
  }
}
