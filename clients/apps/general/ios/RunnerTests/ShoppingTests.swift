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
