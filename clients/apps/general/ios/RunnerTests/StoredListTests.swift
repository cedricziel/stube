import Foundation
import Testing

@testable import Runner

/// The Watch app, which may be closed and opened again. Each one has a file of its own.
private final class Watch {
  let file = URL.temporaryDirectory.appending(path: "\(UUID().uuidString)/list.json")
  let start = Date(timeIntervalSince1970: 1_800_000_000)
  let me = Member(server: "https://home.example", household: "home", account: "me")
  var shopping = Shopping()

  init() { launch() }
  deinit { try? FileManager.default.removeItem(at: file.deletingLastPathComponent()) }

  var stored: Bool { FileManager.default.fileExists(atPath: file.path) }
  var text: String { (try? String(contentsOf: file, encoding: .utf8)) ?? "" }
  func after(_ seconds: TimeInterval) -> Date { start.addingTimeInterval(seconds) }

  func launch(as member: Member?, after seconds: TimeInterval = 0) {
    shopping = Shopping(StoredList(file: file))
    shopping.belongs(to: member, at: after(seconds))
  }
  func launch(after seconds: TimeInterval = 0) { launch(as: me, after: seconds) }

  func page(_ id: String = "l", of member: Member? = nil, lists: [String] = ["l", "b"]) -> [String: Any] {
    var page = ShoppingTests().response
    page["selected"] = id
    page["lists"] = lists.map { ["id": $0, "name": "List \($0)"] }
    page["today"] = "2027-01-15"
    page["chores"] = [["id": "bins", "title": "Bins", "due_on": "2027-01-15", "list": id]]
    let member = member ?? me
    page["member"] = ["household": member.household, "account": member.account]
    return page
  }

  /// The member opens a list, or only Hub with its lists if that is nil.
  func read(
    _ list: String?, _ answer: [String: Any]? = nil, direct: Bool = true,
    after seconds: TimeInterval = 0
  ) {
    let request = shopping.begin(list: list, direct: direct)
    shopping.receive(answer ?? page(list ?? "l"), for: request, at: after(seconds))
  }

  /// Neither the server nor the phone answers.
  func offline(after seconds: TimeInterval) {
    _ = shopping.begin()
    shopping.expire(at: after(seconds))
    shopping.disconnect(at: after(seconds))
  }
}

struct StoredListTests {
  @Test(arguments: [true, false])
  func reopensOffline(direct: Bool) {
    let watch = Watch()
    watch.read("b", direct: direct)
    watch.shopping.close()
    watch.launch(after: 3600)
    watch.offline(after: 3600)
    #expect(watch.shopping.pageForList("b")?.items.map(\.label) == ["Milk"])
    #expect(watch.shopping.directory?.lists.map(\.id) == ["b"])
    #expect(watch.shopping.updated == watch.start)
    #expect(watch.shopping.message == "Offline")
    #expect(watch.shopping.restored)

    // The rows stay while it is read again, and a new answer takes their place.
    let request = watch.shopping.begin(list: "b", direct: direct)
    watch.shopping.expire(at: watch.after(3700))
    #expect(watch.shopping.pageForList("b") != nil)
    watch.shopping.receive(watch.page("b"), for: request, at: watch.after(3700))
    #expect(watch.shopping.message == nil)
    #expect(watch.shopping.deadline == watch.after(3700 + 300))
    let item = watch.shopping.page?.items.first
    let tap = item.flatMap { watch.shopping.toggle($0, list: "b") }
    #expect(tap != nil)
  }

  @Test func offersNoChangesOffline() throws {
    let watch = Watch()
    watch.read("l")
    watch.launch(after: 3600)
    watch.offline(after: 3600)
    let item = try #require(watch.shopping.page?.items.first)
    let tap = watch.shopping.toggle(item, list: "l")
    #expect(tap == nil)
    watch.shopping.draft = "Bread"
    let addition = watch.shopping.confirmAdd(list: "l")
    #expect(addition == nil)
  }

  @Test(arguments: [4 * 3600, -1.0])
  func deletesAfterFourHours(seconds: TimeInterval) {
    let watch = Watch()
    watch.read("l")
    watch.offline(after: 4 * 3600 - 1)
    #expect(watch.shopping.page != nil)
    #expect(watch.shopping.deadline == watch.after(4 * 3600))
    #expect(watch.stored)
    watch.shopping.expire(at: watch.after(seconds))
    #expect(watch.shopping.page == nil)
    #expect(watch.shopping.message == "Offline")
    #expect(!watch.stored)

    watch.read("l")
    #expect(watch.stored)
    watch.launch(after: seconds)
    #expect(!watch.stored)
  }

  @Test func deletesWhatItCannotRead() throws {
    let watch = Watch()
    watch.read("l")
    try #require(watch.stored)
    try Data("{}".utf8).write(to: watch.file)
    watch.launch()
    #expect(!watch.stored)
  }

  @Test(arguments: ["denied", "signedOut"], [true, false])
  func deletesWhenAccessEnds(status: String, late: Bool) throws {
    let watch = Watch()
    watch.read("l")
    try #require(watch.stored)
    let request = watch.shopping.begin(list: "l", direct: true)
    // The member may have left the app before the refusal came.
    if late { watch.shopping.close() }
    watch.shopping.receive(["status": status], for: request, at: watch.start)
    #expect(!watch.stored)
    watch.offline(after: 1)
    #expect(watch.shopping.page == nil)
  }

  @Test func deletesWithTheSignIn() throws {
    let watch = Watch()
    let others = [
      nil, Member(server: "https://other.example", household: "home", account: "me"),
      Member(server: watch.me.server, household: "other", account: "me"),
      Member(server: watch.me.server, household: "home", account: "other"),
    ]
    for other in others {
      watch.launch()
      watch.read("l")
      try #require(watch.stored)
      watch.launch(as: other)
      #expect(!watch.stored)
    }
    watch.launch()
    watch.read("l")
    watch.shopping.endAccess()
    #expect(!watch.stored)
  }

  @Test func deletesWhenTheListIsWithdrawn() throws {
    let watch = Watch()
    watch.read("b")
    try #require(watch.stored)
    watch.launch()
    watch.read(nil, watch.page("l", lists: ["l"]))
    #expect(!watch.stored)
  }

  @Test func staysWithoutAnAnswer() {
    let watch = Watch()
    watch.read("l")
    for status in ["offline", "unavailable", "reset"] {
      watch.read("l", ["status": status], after: 60)
      #expect(watch.stored)
    }
  }

  @Test func keepsOnlyTheListOpenedLast() {
    let watch = Watch()
    // Hub reads the first list by itself. Nobody opened it.
    watch.read(nil)
    #expect(!watch.stored)
    watch.read("l")
    watch.read("b")
    watch.launch()
    watch.read(nil)
    #expect(watch.shopping.page?.selected == "l")
    #expect(watch.text.contains("List b"))
    #expect(!watch.text.contains("List l"))
  }

  @Test func staysAsNewAsTheStartScreen() {
    let watch = Watch()
    watch.read("b")
    // Hub reads the same list by itself for the start screen.
    watch.read(nil, watch.page("b"), after: 600)
    watch.offline(after: 660)
    #expect(watch.shopping.updated == watch.after(600))
    #expect(watch.shopping.deadline == watch.after(600 + 4 * 3600))
  }

  @Test(arguments: [true, false])
  func storesNoChores(direct: Bool) throws {
    let watch = Watch()
    watch.read("l")
    #expect(watch.text.contains("Milk"))
    #expect(!watch.text.contains("Bins"))
    #expect(!watch.text.contains("session"))
    let values = try watch.file.resourceValues(forKeys: [.isExcludedFromBackupKey])
    #expect(values.isExcludedFromBackup == true)

    for id in [Shopping.assigned, Shopping.todayRoute] {
      var page = watch.page(id)
      page["items"] = [] as [Any]
      page["zone"] = "Europe/Berlin"
      page["calendarAvailable"] = true
      watch.read(id, page, direct: direct)
      #expect(watch.shopping.page?.selected == id)
      #expect(!watch.text.contains("Bins"))
      #expect(watch.text.contains("Milk"))
    }
  }

  @Test func withoutASignInNothingIsStored() {
    let watch = Watch()
    watch.launch(as: nil)
    watch.read("l", direct: false)
    #expect(watch.shopping.page != nil)
    #expect(!watch.stored)
  }

  @Test func anotherHouseholdOfThePhoneIsNotStored() throws {
    let watch = Watch()
    for (household, account) in [("other", "me"), ("home", "other")] {
      watch.read("l")
      try #require(watch.stored)
      let other = Member(household: household, account: account)
      watch.read("l", watch.page(of: other), direct: false)
      #expect(!watch.stored)
    }
  }

  @Test func turningItOffWinsOverARead() throws {
    let watch = Watch()
    watch.read("l")
    try #require(watch.stored)
    let reading = watch.shopping.begin(list: "l", direct: true)
    watch.shopping.belongs(to: nil, at: watch.start)
    #expect(!watch.stored)
    watch.shopping.receive(watch.page(), for: reading, at: watch.start)
    #expect(!watch.stored)
  }

  @Test func anOlderAnswerStoresNothing() throws {
    let watch = Watch()
    watch.read("l")
    try #require(watch.stored)
    let older = watch.shopping.begin(list: "l", direct: true)
    watch.read("l", ["status": "denied"])
    watch.shopping.receive(watch.page(), for: older, at: watch.start)
    #expect(!watch.stored)
  }
}
