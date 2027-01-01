import Foundation
import Testing

@testable import Runner

/// My due tasks without the iPhone. Bins is due on 2026-12-25, more than a week ago, so after one
/// completion it is still due, and a second one would be possible.
struct DirectChoresTests {
  private let first = "2026-12-25", second = "2027-01-01"

  private func watch(_ list: String = "assigned") async throws -> DirectWatch {
    let example = try Example("due-chores")
    let watch = try DirectWatch(example, at: example.now(), in: example.zone)
    watch.market.due = ["bins": first]
    await watch.read(list)
    #expect(watch.shopping.page?.weekly.first?.dueOn == first)
    return watch
  }

  @Test func dueChoresMatchHub() async throws {
    let example = try Example("due-chores")
    let answer = try await example.lists().read("assigned", at: example.now(), in: example.zone)
    guard case .reply(var page) = answer else {
      Issue.record("No answer")
      return
    }
    for key in ["status", "context", "member"] {
      let value = page.removeValue(forKey: key)
      #expect(value != nil)
    }
    #expect(page as NSDictionary == example.page)
  }

  @Test func otherPeoplesChoresStayAway() async throws {
    let example = try Example("due-chores")
    let now = try example.now()
    let read = try await example.lists().read("assigned", at: now, in: example.zone)
    for title in ["Pond", "Free", "Gift", "Surprise"] { #expect(!"\(read)".contains(title)) }

    for row in try #require(example.fields["completions"] as? [[String: String]]) {
      let watch = try DirectWatch(example, at: now, in: example.zone)
      var request = Shopping.Request(context: nil, list: row["list"], direct: true)
      request.completion = Shopping.Completion(
        source: row["source"]!, chore: row["chore"]!, due: row["due"]!)
      guard case .reply(let reply) = await watch.lists.answer(request, at: now, in: example.zone)
      else {
        Issue.record("No answer")
        continue
      }
      #expect(reply["status"] as? String == row["status"], "\(row)")
      #expect(watch.market.keys.isEmpty == (row["status"] != "ok"), "\(row)")
    }
  }

  @Test(arguments: ["assigned", "market"])
  func completesOnce(list: String) async throws {
    let watch = try await watch(list)
    watch.shopping.losePhone()
    try await watch.complete()
    #expect(watch.market.due == ["bins": second])
    #expect(watch.shopping.page?.next == second)
    #expect(watch.shopping.page?.weekly.first?.dueOn == second)
    #expect(watch.shopping.completion == nil)
    #expect(watch.market.keys.count == 1)
    #expect(watch.phone.isEmpty)
  }

  /// A 409 for a retry may only say that the first copy still runs.
  @Test(arguments: [
    [Market.Trouble.lostReply], [.lostRequest], [.status(502)], [.status(429)],
    [.lostRequest, .status(409)],
  ])
  func lostReplyCompletesOnce(troubles: [Market.Trouble]) async throws {
    let watch = try await watch()
    for trouble in troubles {
      watch.market.next(trouble)
      try await watch.complete()
      #expect(!watch.shopping.conflict && watch.shopping.message == nil)
    }
    if watch.shopping.completion != nil { try await watch.complete() }
    #expect(watch.shopping.completion == nil)
    #expect(watch.market.due == ["bins": second])
    #expect(Set(watch.market.keys).count == 1)
    #expect(watch.phone.isEmpty)
  }

  /// The refresh failed too, so the row still shows the old date.
  @Test func retryKeepsTheDateThatWasShown() async throws {
    let watch = try await watch()
    let row = try #require(watch.shopping.page?.weekly.first)
    let tap = watch.shopping.complete(row, list: "assigned", .server)
    let request = try #require(tap)
    watch.market.next(.lostReply)
    let example = try Example("due-chores")
    _ = await watch.lists.answer(request, at: try example.now(), in: example.zone)
    watch.shopping.receive(["status": "unavailable"], for: request, at: .now)
    // The date may change under the finger while the list is read again.
    let refresh = watch.shopping.begin(list: "assigned", direct: true)
    let early = watch.shopping.complete(row, list: "assigned", .server)
    #expect(early == nil)
    watch.shopping.receive(["status": "unavailable"], for: refresh, at: .now)
    try await watch.complete()
    #expect(watch.market.due == ["bins": second])
    #expect(watch.shopping.page?.next == second)
    #expect(Set(watch.market.keys).count == 1)
  }

  @Test func firstCopyEndsAfterTheRetry() async throws {
    let watch = try await watch()
    let row = try #require(watch.shopping.page?.weekly.first)
    watch.market.next(.lostRequest)
    try await watch.complete()
    watch.market.next(.status(409))
    try await watch.complete()
    #expect(watch.shopping.completion != nil)
    watch.market.due = ["bins": second]
    await watch.read()
    #expect(watch.shopping.completion == nil)
    let again = watch.shopping.complete(row, list: "assigned", .server)
    #expect(again == nil)
    #expect(watch.market.due == ["bins": second])
  }

  @Test(arguments: [409, 412, nil])
  func changedDateAsksAgain(status: Int?) async throws {
    let watch = try await watch()
    if let status { watch.market.next(.status(status)) } else { watch.market.due = ["bins": second] }
    try await watch.complete()
    #expect(watch.shopping.conflict)
    #expect(watch.shopping.completion == nil)
    #expect(watch.market.keys.count == (status == nil ? 0 : 1))
    #expect(watch.market.due == ["bins": status == nil ? second : first])
  }

  @Test(arguments: [403, 404])
  func deniedCompletionChangesNothing(status: Int) async throws {
    let watch = try await watch()
    watch.market.next(.status(status))
    try await watch.complete()
    #expect(watch.shopping.page == nil && watch.shopping.completion == nil)
    #expect(watch.market.due == ["bins": first])
    #expect(watch.phone.isEmpty)
  }

  @Test func renewedAccessKeepsTheKey() async throws {
    let watch = try await watch()
    watch.market.next(.status(401))
    try await watch.complete()
    #expect(watch.market.due == ["bins": second])
    #expect(watch.market.keys.count == 2 && Set(watch.market.keys).count == 1)
    watch.market.next(.status(401), .status(401))
    try await watch.complete()
    #expect(watch.ended && watch.store.token == nil)
    #expect(watch.phone.isEmpty)
  }

  @Test(arguments: [nil, Market.Trouble.lostReply, .unsent, .status(401)])
  func turnedOffDuringACompletion(trouble: Market.Trouble?) async throws {
    let watch = try await watch()
    watch.market.arrived = { [store = watch.store] in try? store.save(nil) }
    if let trouble { watch.market.next(trouble) }
    try await watch.complete()
    #expect(watch.ended)
    #expect(watch.phone.isEmpty)
    #expect(watch.shopping.page == nil && watch.shopping.completion == nil)
  }

  @Test func unsentCompletionMayUseThePhone() async throws {
    let watch = try await watch()
    try await watch.readByPhone("assigned")
    watch.market.next(.unsent)
    try await watch.complete()
    #expect(watch.market.keys.isEmpty)
    #expect(watch.phone.map(\.completion?.due) == [first])
    #expect(watch.phone.first?.arguments["context"] == "session")
    // From then on only the phone may get it.
    watch.shopping.interrupt()
    await watch.read()
    let way = watch.shopping.way(to: "assigned", tapped: true, signedIn: true, serverGone: false)
    #expect(way == .phone)
    watch.shopping.losePhone()
    #expect(watch.shopping.changeNeedsPhone)
  }
}
