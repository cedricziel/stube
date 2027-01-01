import Foundation
import Testing

@testable import Runner

struct ShoppingTests {
  let now = Date()
  let response: [String: Any] = [
    "status": "ok", "context": "session", "household": "Home",
    "lists": [["id": "l", "name": "Market"], ["id": "b", "name": "Bakery"]],
    "selected": "l", "items": [["id": "i", "label": "Milk", "checked": false, "revision": 2]],
  ]

  @Test func lockedPhoneLoadsSharedList() throws {
    var reader = Shopping()
    let first = reader.begin()
    #expect(first.arguments.isEmpty)
    let bridge = ShoppingBridge()
    let reply = bridge.reply(response, generation: bridge.generation, paired: true)
    reader.receive(reply, for: first, at: now)
    #expect(reader.page?.items.first?.label == "Milk")
    let refresh = reader.begin()
    #expect(refresh.arguments == ["context": "session", "list": "l"])
    var renamed = response
    renamed["lists"] = [["id": "l", "name": "New market"]]
    reader.receive(renamed, for: refresh, at: now)
    #expect(reader.page?.name == "New market")
  }

  @Test func oldHouseholdReplyIsDiscarded() {
    var reader = Shopping()
    let old = reader.begin()
    reader.clear()
    reader.receive(response, for: old, at: now)
    #expect(reader.page == nil)
    let fresh = reader.begin()
    reader.receive(response, for: fresh, at: now)
    let next = reader.begin()
    var other = response
    other["context"] = "other"
    reader.receive(other, for: next, at: now)
    #expect(reader.page == nil)
  }

  @Test func disconnectedListExpires() {
    var reader = Shopping()
    let first = reader.begin()
    reader.receive(response, for: first, at: now)
    reader.disconnect(at: now.addingTimeInterval(299))
    #expect(reader.page?.lists.map(\.id) == ["l"])
    #expect(reader.updated == now)
    reader.expire(at: now.addingTimeInterval(300))
    #expect(reader.page == nil)
    #expect(reader.begin().arguments["context"] == "session")
  }

  @Test(arguments: ["denied", "signedOut", "reset", "unavailable"])
  func accessLost(status: String) {
    var reader = Shopping()
    let first = reader.begin()
    reader.receive(response, for: first, at: now)
    let superseded = reader.begin()
    let request = reader.begin(list: "b")
    #expect(request.arguments == ["context": "session", "list": "b"])
    reader.receive(["status": status], for: request, at: now)
    reader.receive(response, for: superseded, at: now)
    #expect(reader.page == nil)
    #expect(reader.face == nil)
    let recovery = reader.begin()
    if status == "denied" || status == "unavailable" {
      #expect(recovery.arguments == ["context": "session"])
    } else {
      #expect(recovery.arguments.isEmpty)
    }
  }
}

@Test func phoneDropsLateReplyAndRejectsUnpairedRequests() throws {
  var bridge = ShoppingBridge()
  var ticket: UUID?
  let sent = bridge.forward([:], paired: true) { arguments, generation in
    #expect(arguments.isEmpty)
    ticket = generation
  }
  #expect(sent)
  let generation = try #require(ticket)
  let page = ShoppingTests().response
  #expect(bridge.reply(page, generation: generation, paired: false)["items"] == nil)
  bridge.invalidate()
  #expect(bridge.reply(page, generation: generation, paired: true)["items"] == nil)
  for (message, paired) in [([:], false), (["list": "l"], true), (["url": "remote"], true)] {
    let accepted = bridge.forward(message, paired: paired) { _, _ in Issue.record("Forwarded") }
    #expect(!accepted)
  }
}

@Test func closingViewRequiresRevalidation() {
  var reader = Shopping()
  let first = reader.begin()
  reader.receive(ShoppingTests().response, for: first, at: .now)
  let pending = reader.begin()
  reader.close()
  reader.receive(ShoppingTests().response, for: pending, at: .now)
  #expect(reader.page == nil)
  let resume = reader.begin()
  #expect(resume.arguments == ["context": "session", "list": "l"])
  reader.receive(["status": "offline"], for: resume, at: .now)
  #expect(reader.page == nil)
}

@Test func phoneOnlyReturnsShoppingFields() throws {
  let bridge = ShoppingBridge()
  var value = ShoppingTests().response
  value["secret"] = "omit"
  let result = bridge.reply(value, generation: bridge.generation, paired: true)
  #expect(result["secret"] == nil)
  #expect(result["status"] as? String == "ok")
  #expect(result["items"] != nil)
}

extension ShoppingTests {
  @Test func installedWatchBuild() {
    let info = ["CFBundleShortVersionString": "1.2.3", "CFBundleVersion": "45"]
    #expect(Shopping.buildLabel(info) == "1.2.3 (45)")
    #expect(Shopping.buildLabel([:]) == nil)
  }

  @Test func switchToChores() {
    var reader = Shopping()
    var value = response
    value["lists"] = [["id": "l", "name": "Market"], ["id": "c", "name": "Chores"]]
    let first = reader.begin()
    reader.receive(value, for: first, at: now)
    #expect(reader.pageForList("c") == nil)
    let next = reader.begin(list: "c")
    #expect(next.arguments == ["context": "session", "list": "c"])
    value["selected"] = "c"
    value["items"] = []
    value["chores"] = [["id": "bins", "title": "Bins", "due_on": "2026-12-31"]]
    reader.receive(value, for: next, at: now)
    #expect(reader.page?.name == "Chores")
    #expect(reader.page?.chores?.first?.title == "Bins")
    #expect(reader.pageForList("l")?.name == "Market")
    #expect(reader.pageForList("c")?.name == "Chores")
    #expect(reader.begin().list == "c")
  }

  @Test func mixedList() throws {
    var value = response
    value["items"] = [
      ["id": "a", "label": "Milk", "checked": true, "revision": 1],
      ["id": "b", "label": "Tea", "checked": false, "revision": 1],
    ]
    value["chores"] = [
      ["id": "a", "title": "Wash", "due_on": "2027-01-03"],
      ["id": "b", "title": "Bins", "due_on": "2026-12-31"],
    ]
    var reader = Shopping()
    let request = reader.begin()
    reader.receive(value, for: request, at: now)
    let page = try #require(reader.pageForList("l"))
    #expect(page.remaining.map(\.label) == ["Tea"])
    #expect(page.weekly.map(\.title) == ["Bins", "Wash"])
    #expect(page.completed.map(\.label) == ["Milk"])
  }

  @Test func weeklyRows() throws {
    var value = response
    value["items"] = []
    value["chores"] = [
      ["id": "c", "title": "Bins", "due_on": "2026-12-31", "secret": "omit"]
    ]
    let bridge = ShoppingBridge()
    let reply = bridge.reply(value, generation: bridge.generation, paired: true)
    let rows = try #require(reply["chores"] as? [[String: String]])
    #expect(rows == [["id": "c", "title": "Bins", "due_on": "2026-12-31"]])
    var reader = Shopping()
    let first = reader.begin()
    reader.receive(reply, for: first, at: now)
    #expect(reader.page?.chores?.first?.title == "Bins")
    #expect(reader.showsEmpty == false)
    reader.disconnect(at: now)
    #expect(reader.page?.chores == nil)
    #expect(reader.showsEmpty == false)
    value["chores"] = nil
    let refresh = reader.begin()
    reader.receive(value, for: refresh, at: now)
    #expect(!reader.showsEmpty)
    #expect(reader.weeklyUnavailable)
    value["chores"] = []
    let complete = reader.begin()
    reader.receive(value, for: complete, at: now)
    #expect(!reader.weeklyUnavailable)
    #expect(reader.showsEmpty)
  }

  @Test func weekOfAnotherApp() throws {
    var value = response
    value["chores"] = [
      ["id": "c", "title": "Bins", "due_on": "2026-12-31", "repeats_on_phone": true],
      ["id": "d", "title": "Wash", "due_on": "2027-01-03"],
    ]
    let bridge = ShoppingBridge()
    let reply = bridge.reply(value, generation: bridge.generation, paired: true)
    var reader = Shopping()
    let request = reader.begin()
    reader.receive(reply, for: request, at: now)
    let weekly = try #require(reader.page?.weekly)
    #expect(weekly.map(\.repeatsOnPhone) == [true, nil])
  }

  @Test func wristResume() {
    var reader = Shopping()
    let first = reader.begin()
    reader.receive(response, for: first, at: now)
    let pending = reader.begin()
    reader.suspend()
    var revoked = reader
    let retry = revoked.receive(["status": "denied"], for: pending, at: now)
    #expect(!retry)
    #expect(revoked.page == nil)
    reader.receive(response, for: pending, at: now.addingTimeInterval(250))
    let resume = reader.begin()
    #expect(resume.arguments == ["context": "session", "list": "l"])
    #expect(reader.page?.items.first?.label == "Milk")
    reader.receive(["status": "offline"], for: resume, at: now.addingTimeInterval(299))
    #expect(reader.updated == now)
    reader.expire(at: now.addingTimeInterval(300))
    #expect(reader.page == nil)
  }

  @Test func revalidation() {
    var reader = Shopping()
    let first = reader.begin()
    reader.receive(response, for: first, at: now)
    reader.close()
    let resume = reader.begin()
    let reset = ["status": "reset"]
    let retry = reader.receive(reset, for: resume, at: now)
    #expect(retry)
    #expect(reader.page == nil)
    let discovery = reader.begin()
    #expect(discovery.arguments.isEmpty)
    let stale = reader.receive(reset, for: resume, at: now)
    #expect(!stale)
    var denied = reader
    let again = denied.receive(reset, for: discovery, at: now)
    #expect(!again)
    var fresh = response
    fresh["context"] = "new"
    fresh["selected"] = "b"
    reader.receive(fresh, for: discovery, at: now)
    #expect(reader.page?.name == "Bakery")
  }
}

extension ShoppingTests {
  @Test func checkAndUndoRespectRevision() throws {
    var reader = Shopping()
    let first = reader.begin()
    reader.receive(response, for: first, at: now)
    let item = try #require(reader.page?.items.first)
    let checkRequest = reader.toggle(item, list: "l")
    let check = try #require(checkRequest)
    #expect(check.arguments["revision"] == "2")
    #expect(check.arguments["checked"] == "true")
    #expect(reader.page?.remaining.count == 1)
    let duplicate = reader.toggle(item, list: "l")
    #expect(duplicate == nil)
    let bridge = ShoppingBridge()
    #expect(bridge.forward(check.arguments, paired: true) { _, _ in })
    reader.disconnect(at: now)
    let offline = reader.toggle(item, list: "l")
    #expect(offline == nil)
    let refresh = reader.begin()
    reader.receive(response, for: refresh, at: now)
    let retryRequest = reader.toggle(item, list: "l")
    let retry = try #require(retryRequest)
    #expect(retry.arguments == check.arguments)
    var saved = response
    saved["items"] = [["id": "i", "label": "Milk", "checked": true, "revision": 3]]
    reader.receive(saved, for: retry, at: now)
    #expect(reader.face?.count == 0)
    let done = try #require(reader.page?.completed.first)
    let undoRequest = reader.toggle(done, list: "l")
    let undo = try #require(undoRequest)
    #expect(undo.arguments["key"] != check.arguments["key"])
    #expect(undo.arguments["revision"] == "3")
    #expect(undo.arguments["checked"] == "false")
    let reload = reader.receive(["status": "conflict"], for: undo, at: now)
    #expect(reload)
    #expect(reader.unconfirmed == nil)
    let fetch = reader.begin()
    #expect(fetch.arguments["item"] == nil)
    reader.receive(["status": "denied"], for: fetch, at: now)
    #expect(reader.page == nil)
  }

  @Test func lostCompletionAdvancesOnce() throws {
    var reader = Shopping()
    var assigned = response
    assigned["selected"] = "assigned"
    assigned["today"] = "2027-01-03"
    assigned["items"] = []
    assigned["chores"] = [["id": "c", "title": "Bins", "due_on": "2026-12-25", "list": "l"]]
    let bridge = ShoppingBridge()
    let reply = bridge.reply(assigned, generation: bridge.generation, paired: true)
    let first = reader.begin()
    reader.receive(response, for: first, at: now)
    let fetch = reader.begin(list: "assigned")
    reader.receive(reply, for: fetch, at: now)
    #expect(reader.face == nil)
    let row = try #require(reader.page?.weekly.first)
    let intent = reader.complete(row, list: "assigned")
    let edit = try #require(intent)
    #expect(edit.arguments["due"] == "2026-12-25")
    #expect(edit.arguments["source"] == "l")
    #expect(bridge.forward(edit.arguments, paired: true) { _, _ in })
    let duplicate = reader.complete(row, list: "assigned")
    #expect(duplicate == nil)
    reader.disconnect(at: now)
    #expect(reader.page?.chores == nil)
    let refresh = reader.begin()
    reader.receive(reply, for: refresh, at: now)
    let retry = reader.complete(row, list: "assigned")
    #expect(retry?.arguments == edit.arguments)
    let conflict = reader.receive(["status": "conflict"], for: try #require(retry), at: now)
    #expect(conflict)
    let reconcile = reader.begin()
    #expect(reconcile.arguments["chore"] == nil)
    assigned["chores"] = [["id": "c", "title": "Bins", "due_on": "2027-01-01", "list": "l"]]
    reader.receive(assigned, for: reconcile, at: now)
    let stale = reader.complete(row, list: "assigned")
    #expect(stale == nil)
    #expect(reader.completion == nil)
    let current = try #require(reader.page?.weekly.first)
    let newIntent = reader.complete(current, list: "assigned")
    let next = try #require(newIntent)
    #expect(next.arguments["key"] != edit.arguments["key"])
    assigned["next"] = "2027-01-08"
    assigned["chores"] = []
    let saved = bridge.reply(assigned, generation: bridge.generation, paired: true)
    reader.receive(saved, for: next, at: now)
    #expect(reader.page?.next == "2027-01-08")
    #expect(reader.showsEmpty)
    reader.disconnect(at: now)
    #expect(reader.page?.next == nil)
  }
}

extension ShoppingTests {
  @Test func faceCountExpires() throws {
    var reader = Shopping()
    let request = reader.begin()
    var mixed = response
    mixed["chores"] = [["id": "c", "title": "Sweep", "due_on": "2026-01-01"]]
    reader.receive(mixed, for: request, at: now)
    reader.close()
    let face = try #require(reader.face)
    #expect(face.value(at: now) == 1)
    #expect(face.value(at: now.addingTimeInterval(300)) == nil)
    #expect(face.value(at: now.addingTimeInterval(-1)) == nil)
    let fields =
      try JSONSerialization.jsonObject(with: JSONEncoder().encode(face)) as? [String: Any]
    #expect(Set(fields?.keys.map { $0 } ?? []) == ["count", "deadline"])
    reader.disconnect(at: now)
    #expect(reader.face == nil)
  }

  @Test func nextVisibleOccurrenceToday() throws {
    let berlin = try #require(TimeZone(identifier: "Europe/Berlin"))
    let instant = try Date("2027-03-27T23:30:00Z", strategy: .iso8601)
    let request = ShoppingBridge.todayWindow(at: instant, zone: berlin)
    #expect(request["from"] == "2027-03-28")
    #expect(request["to"] == "2027-03-29")
    #expect(request["zone"] == berlin.identifier)
    let bridge = ShoppingBridge()
    #expect(!bridge.forward(["list": "today", "zone": "UTC"], paired: true) { _, _ in })
    let sent = bridge.forward(["list": "today"], paired: true) { args, _ in
      #expect(args["zone"] == TimeZone.current.identifier)
    }
    #expect(sent)
  }

  @Test func deniedSectionClearsIndependently() throws {
    let bridge = ShoppingBridge()
    var reader = Shopping()
    let first = reader.begin(list: "today")
    var day: [String: Any] = [
      "context": "session", "household": "Home", "status": "ok",
      "selected": "today", "items": [], "lists": [], "zone": "Europe/Berlin",
      "calendarAvailable": true, "event": ["title": "Lunch", "start": "2027-03-28T13:00:00+02:00"],
      "chores": [["id": "w", "list": "l", "title": "Bins", "due_on": "2027-03-27"]],
    ]
    let nearMidnight = try Date("2027-03-28T21:59:30Z", strategy: .iso8601)
    let reply = bridge.reply(day, generation: bridge.generation, paired: true)
    reader.receive(reply, for: first, at: nearMidnight)
    #expect(reader.face == nil)
    #expect(reader.deadline == nearMidnight.addingTimeInterval(30))
    #expect(reader.page?.weekly.first?.list == "l")
    let stale = reader.begin(list: "today")
    let list = reader.begin(list: "l")
    reader.receive(response, for: list, at: now)
    let back = reader.begin(list: "today")
    day["chores"] = nil
    reader.receive(day, for: back, at: now)
    reader.receive(response, for: stale, at: now)
    #expect(reader.page?.chores == nil)
    #expect(reader.page?.event?.title == "Lunch")
    reader.disconnect(at: now)
    #expect(reader.page == nil)
  }
}

extension ShoppingTests {
  @Test func confirmedMilkAppearsOnce() throws {
    var reader = Shopping()
    reader.receive(response, for: reader.begin(), at: now)
    reader.draft = "  Milk "
    #expect(reader.reviewLabel == "Milk")
    let refresh = reader.begin()
    #expect(refresh.arguments["label"] == nil)
    reader.receive(response, for: refresh, at: now)
    reader.draft = nil
    #expect(reader.confirmAdd(list: "l") == nil)
    reader.draft = "   "
    #expect(reader.confirmAdd(list: "l") == nil)
    reader.draft = "  Milk "
    #expect(reader.confirmAdd(list: "b") == nil)
    let confirmed = reader.confirmAdd(list: "l")
    let add = try #require(confirmed)
    #expect(reader.draft == nil)
    #expect(reader.confirmAdd(list: "l") == nil)
    let bridge = ShoppingBridge()
    let accepted = bridge.forward(add.arguments, paired: true) { args, _ in
      #expect(args["label"] == "Milk")
      #expect(args["list"] == "l")
      #expect(args["context"] == "session")
      #expect(UUID(uuidString: args["key"] ?? "") != nil)
    }
    #expect(accepted)
    reader.disconnect(at: now)
    #expect(reader.confirmAdd(list: "l") == nil)
    let reconnect = reader.begin()
    #expect(reconnect.arguments["label"] == nil)
    reader.receive(response, for: reconnect, at: now)
    let resend = reader.confirmAdd(list: "l")
    let retry = try #require(resend)
    #expect(retry.arguments == add.arguments)
    reader.receive(response, for: retry, at: now)
    #expect(reader.addition == nil)
    #expect(reader.confirmAdd(list: "l") == nil)
  }

  @Test func addStaysInTheReviewedList() throws {
    var reader = Shopping()
    reader.receive(response, for: reader.begin(), at: now)
    reader.draft = "Milk"
    var bakery = response
    bakery["selected"] = "b"
    reader.receive(bakery, for: reader.begin(list: "b"), at: now)
    #expect(reader.draft == nil)
    #expect(reader.confirmAdd(list: "b") == nil)
    reader.draft = "Bread"
    let request = reader.confirmAdd(list: "b")
    let add = try #require(request)
    let refresh = reader.receive(["status": "conflict"], for: add, at: now)
    #expect(refresh)
    #expect(reader.addition == nil)
    #expect(reader.begin().arguments["label"] == nil)
    reader.clear()
    reader.receive(bakery, for: add, at: now)
    #expect(reader.page == nil)
  }

  @Test(arguments: ["denied", "reset", "signedOut"])
  func rejectedAddClearsRetry(status: String) throws {
    var reader = Shopping()
    reader.receive(response, for: reader.begin(), at: now)
    reader.draft = "Milk"
    let confirmed = reader.confirmAdd(list: "l")
    let add = try #require(confirmed)
    reader.receive(["status": status], for: add, at: now)
    #expect(reader.page == nil)
    #expect(reader.addition == nil)
    #expect(reader.draft == nil)
  }
}

extension ShoppingTests {
  /// A reader that opened Market, then Bakery.
  private func visited() -> Shopping {
    var reader = Shopping()
    reader.receive(response, for: reader.begin(), at: now)
    var bakery = response
    bakery["selected"] = "b"
    bakery["items"] = []
    reader.receive(bakery, for: reader.begin(list: "b"), at: now.addingTimeInterval(60))
    return reader
  }

  @Test func visitedListOpensWithItsRows() {
    var reader = visited()
    let reopened = reader.reopen("l", at: now.addingTimeInterval(299))
    #expect(reopened)
    #expect(reader.page?.items.first?.label == "Milk")
    #expect(reader.updated == now)
    #expect(reader.begin().arguments == ["context": "session", "list": "l"])
    let again = reader.reopen("l", at: now)
    #expect(!again)
    let unknown = reader.reopen("never", at: now)
    #expect(!unknown)
  }

  @Test func visitedListExpires() {
    var reader = visited()
    let reopened = reader.reopen("l", at: now.addingTimeInterval(300))
    #expect(!reopened)
    reader.expire(at: now.addingTimeInterval(300))
    #expect(reader.pageForList("l") == nil)
    #expect(reader.pageForList("b") != nil)
  }

  @Test func expiredPageIsNotShownDuringAChange() {
    let reader = visited()
    #expect(reader.pageForList("l", at: now.addingTimeInterval(299)) != nil)
    #expect(reader.pageForList("l", at: now.addingTimeInterval(300)) == nil)
  }

  @Test(arguments: ["denied", "signedOut", "reset", "unavailable", "offline"])
  func visitedListsGoWithAccess(status: String) {
    var reader = visited()
    reader.receive(["status": status], for: reader.begin(), at: now.addingTimeInterval(60))
    #expect(reader.pageForList("l") == nil)
    let reopened = reader.reopen("l", at: now.addingTimeInterval(60))
    #expect(!reopened)
    reader = visited()
    reader.close()
    #expect(reader.pageForList("l") == nil)
  }

  @Test func listNoLongerSharedIsForgotten() {
    var reader = visited()
    var bakery = response
    bakery["selected"] = "b"
    bakery["lists"] = [["id": "b", "name": "Bakery"]]
    reader.receive(bakery, for: reader.begin(), at: now.addingTimeInterval(60))
    #expect(reader.pageForList("l") == nil)
  }

  /// A reader that opened My due tasks, then Today, both with a chore from Market.
  private func summaries(todayChores: Bool) -> Shopping {
    var reader = Shopping()
    let chores = [["id": "c", "title": "Bins", "due_on": "2026-12-25", "list": "l"]]
    var assigned = response
    assigned["selected"] = "assigned"
    assigned["items"] = []
    assigned["today"] = "2027-01-03"
    assigned["chores"] = chores
    reader.receive(assigned, for: reader.begin(list: "assigned"), at: now)
    var day: [String: Any] = [
      "context": "session", "household": "Home", "status": "ok", "selected": "today",
      "items": [], "lists": [], "zone": "Europe/Berlin", "calendarAvailable": true,
    ]
    if todayChores { day["chores"] = chores }
    reader.receive(day, for: reader.begin(list: "today"), at: now)
    return reader
  }

  @Test func todayWithoutTasksForgetsChores() {
    let allowed = summaries(todayChores: true)
    #expect(allowed.pageForList("assigned")?.chores?.count == 1)
    let refused = summaries(todayChores: false)
    #expect(refused.pageForList("assigned") == nil)
    #expect(refused.pageForList("today") != nil)
  }

  @Test(arguments: [true, false])
  func summariesForgetUnsharedLists(shared: Bool) {
    var reader = summaries(todayChores: true)
    var bakery = response
    bakery["selected"] = "b"
    if !shared { bakery["lists"] = [["id": "b", "name": "Bakery"]] }
    reader.receive(bakery, for: reader.begin(list: "b"), at: now)
    #expect((reader.pageForList("assigned") != nil) == shared)
    #expect((reader.pageForList("today") != nil) == shared)
    #expect(reader.pageForList("b") != nil)
  }

  @Test func offlineShowsTheReopenedList() {
    var reader = visited()
    let reopened = reader.reopen("l", at: now.addingTimeInterval(60))
    #expect(reopened)
    reader.disconnect(at: now.addingTimeInterval(60))
    #expect(reader.page?.name == "Market")
    #expect(reader.pageForList("b") == nil)
  }

  @Test func listsStayWhileTodayIsOpen() {
    var reader = visited()
    let day: [String: Any] = [
      "context": "session", "household": "Home", "status": "ok", "selected": "today",
      "items": [], "lists": [], "zone": "Europe/Berlin", "calendarAvailable": true, "chores": [],
    ]
    reader.receive(day, for: reader.begin(list: "today"), at: now)
    #expect(reader.directory?.lists.map(\.id) == ["l", "b"])
    let reopened = reader.reopen("l", at: now)
    #expect(reopened)
    #expect(reader.pageForList("today") != nil)
    reader.clockChanged()
    #expect(reader.pageForList("today") == nil)
  }

  @Test func tapDuringARefreshCounts() throws {
    var reader = visited()
    let reopened = reader.reopen("l", at: now)
    #expect(reopened)
    let refresh = reader.begin()
    #expect(reader.loading)
    #expect(!reader.writing)
    let item = try #require(reader.page?.items.first)
    let tap = reader.toggle(item, list: "l")
    let check = try #require(tap)
    #expect(reader.writing)
    reader.receive(response, for: refresh, at: now)
    #expect(reader.writing)
    let second = reader.toggle(item, list: "l")
    #expect(second == nil)
    #expect(check.arguments["checked"] == "true")
  }

  @Test func waitingTapBlocksAnother() throws {
    var reader = visited()
    #expect(reader.page?.name == "Bakery")
    let back = reader.reopen("l", at: now)
    #expect(back)
    let item = try #require(reader.page?.items.first)
    reader.interrupt(holding: true)
    #expect(reader.writing)
    let other = reader.toggle(item, list: "l")
    #expect(other == nil)
    reader.release()
    let sent = reader.toggle(item, list: "l")
    #expect(sent?.change?.item == "i")
    #expect(!reader.holding)
  }

  @Test func waitingAddKeepsItsName() {
    var reader = visited()
    reader.edit("Milk")
    reader.interrupt(holding: true)
    reader.edit("Eggs")
    reader.edit(nil)
    reader.release()
    let add = reader.confirmAdd(list: "b")
    #expect(add?.addition?.label == "Milk")
  }

  @Test func lostCompletionForgetsOtherPages() throws {
    var reader = Shopping()
    var list = response
    list["today"] = "2027-01-03"
    list["items"] = []
    list["chores"] = [["id": "c", "title": "Bins", "due_on": "2026-12-25", "list": "l"]]
    var assigned = list
    assigned["selected"] = "assigned"
    reader.receive(assigned, for: reader.begin(list: "assigned"), at: now)
    reader.receive(list, for: reader.begin(list: "l"), at: now)
    let row = try #require(reader.page?.weekly.first)
    let sent = reader.complete(row, list: "l")
    #expect(sent != nil)
    reader.interrupt()
    list["chores"] = [["id": "c", "title": "Bins", "due_on": "2027-01-08"]]
    reader.receive(list, for: reader.begin(), at: now)
    #expect(reader.completion == nil)
    #expect(reader.pageForList("assigned") == nil)
    #expect(reader.pageForList("l") != nil)
  }

  @Test func shortInterruptionKeepsTheRows() {
    var reader = visited()
    let lost = reader.begin()
    reader.interrupt()
    #expect(reader.interrupted)
    #expect(!reader.loading)
    #expect(reader.message == nil)
    #expect(reader.page?.name == "Bakery")
    reader.receive(["status": "denied"], for: lost, at: now)
    #expect(reader.page != nil)
    var back = reader
    _ = back.begin()
    #expect(!back.interrupted)
    reader.disconnect(at: now)
    #expect(!reader.interrupted)
    #expect(reader.message == "Offline")
  }
}
