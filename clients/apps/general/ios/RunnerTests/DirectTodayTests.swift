import Foundation
import Testing

@testable import Runner

/// What the calendar was asked for, and its answers.
private final class Day: @unchecked Sendable {
  private let lock = NSLock()
  private let pages: [Data]
  private var queries: [[String: String]] = []
  private var failures: [String: any Error] = [:]
  private var statuses: [String: Int] = [:]

  /// Answers as the example says, without hidden calendars only if asked for `shown`.
  init(_ example: Example, _ day: [String: Any]) throws {
    let common = example.fields["event"] as! [String: Any]
    let pages = day["pages"] as! [[[String: Any]]]
    self.pages = try pages.enumerated().map { place, rows in
      var answer: [String: Any] = [
        "incomplete": day["incomplete"] ?? false,
        "items": rows.map { common.merging($0) { $1 } },
      ]
      if place + 1 < pages.count { answer["next_cursor"] = "\(place + 1)" }
      return try JSONSerialization.data(withJSONObject: answer)
    }
  }

  var asked: [[String: String]] { lock.withLock { queries } }
  func answer(_ part: String, _ status: Int) { lock.withLock { statuses[part] = status } }
  func fail(_ part: String, _ error: any Error) { lock.withLock { failures[part] = error } }

  func answer(_ request: URLRequest) throws -> (Int, Data)? {
    try lock.withLock {
      let part = request.url!.lastPathComponent
      if let failure = failures[part] { throw failure }
      if let status = statuses[part] { return (status, Data()) }
      guard part == "occurrences" else { return nil }
      let items = URLComponents(url: request.url!, resolvingAgainstBaseURL: false)!.queryItems!
      var query = Dictionary(uniqueKeysWithValues: items.map { ($0.name, $0.value!) })
      let page = Int(query.removeValue(forKey: "cursor") ?? "0")!
      queries.append(query)
      guard query["shown"] == "true" else {
        return (200, Data(String(decoding: pages[page], as: UTF8.self)
          .replacingOccurrences(of: "Lunch", with: "Hidden").utf8))
      }
      return (200, pages[page])
    }
  }
}

struct DirectTodayTests {
  private func days() throws -> (Example, [[String: Any]]) {
    let example = try Example("today")
    return (example, try #require(example.fields["days"] as? [[String: Any]]))
  }

  private func read(
    _ day: Day, _ example: Example, at now: Date? = nil, _ store: WatchMemory = WatchMemory(),
    _ tokens: WatchTokens = WatchTokens(["r0"])
  ) async throws -> DirectLists.Answer {
    let lists = try example.lists(store, tokens) { try day.answer($0) }
    return try await lists.read("today", at: now ?? example.now(), in: example.zone)
  }

  private func page(_ answer: DirectLists.Answer) throws -> Shopping.Page {
    guard case .reply(let fields) = answer else { throw CocoaError(.coderValueNotFound) }
    var reader = Shopping()
    reader.receive(fields, for: reader.begin(list: "today", direct: true), at: .now)
    return try #require(reader.page)
  }

  @Test func nextEventMatchesHub() async throws {
    let (example, days) = try days()
    for day in days {
      guard case .reply(var fields) = try await read(Day(example, day), example) else {
        Issue.record("No answer")
        return
      }
      for key in ["status", "context", "member"] {
        let value = fields.removeValue(forKey: key)
        #expect(value != nil)
      }
      var expected = example.page as! [String: Any]
      expected["calendarAvailable"] = day["unavailable"] as? Bool != true
      expected["event"] = day["event"]
      #expect(fields as NSDictionary == expected as NSDictionary, "\(day["about"]!)")
    }
  }

  @Test func hiddenCalendarStaysHidden() async throws {
    let (example, days) = try days()
    let day = try Day(example, days[0])
    let read = try await read(day, example)
    #expect(!"\(read)".contains("Hidden"))
    #expect(day.asked.count == 2)
    for query in day.asked {
      #expect(
        query == [
          "from": "2027-03-28", "to": "2027-03-29", "time_zone": "Europe/Berlin", "shown": "true",
        ])
    }
  }

  @Test func midnightStartsANewDay() async throws {
    let (example, days) = try days()
    let day = try Day(example, days[0])
    // Two seconds before the 28th, which has only 23 hours.
    let evening = try Date("2027-03-27T22:59:58Z", strategy: .iso8601)
    var reader = Shopping()
    let request = reader.begin(list: "today", direct: true)
    guard case .reply(let old) = try await read(day, example, at: evening) else { return }
    reader.receive(old, for: request, at: evening)
    #expect(reader.page?.today == "2027-03-27")
    let midnight = evening.addingTimeInterval(2)
    #expect(reader.deadline == midnight)
    reader.expire(at: midnight)
    #expect(reader.page == nil)
    #expect(reader.pageForList("today", at: midnight) == nil)

    let next = reader.begin(list: "today", direct: true)
    guard case .reply(let new) = try await read(day, example, at: midnight) else { return }
    reader.receive(new, for: next, at: midnight)
    #expect(reader.page?.today == "2027-03-28")
    #expect(day.asked.last?["from"] == "2027-03-28")
    // The Watch is now in another time zone.
    reader.clockChanged()
    #expect(reader.pageForList("today", at: midnight) == nil)
  }

  @Test(arguments: [403, 404, 500])
  func deniedCalendarKeepsChores(status: Int) async throws {
    let (example, days) = try days()
    let day = try Day(example, days[0])
    day.answer("occurrences", status)
    let chores = try page(await read(day, example))
    #expect(chores.calendarAvailable == false && chores.event == nil)
    #expect(chores.chores?.map(\.id) == ["plants", "lawn"])

    for part in ["lists", "chores"] {
      let day = try Day(example, days[0])
      day.answer(part, status)
      let event = try page(await read(day, example))
      #expect(event.chores == nil)
      #expect(event.calendarAvailable == true && event.event?.title == "Lunch")
    }
  }

  @Test(arguments: ["occurrences", "chores"])
  func anEndedSignInEndsBoth(part: String) async throws {
    let (example, days) = try days()
    let day = try Day(example, days[0])
    day.answer(part, 410)
    let gone = try await read(day, example)
    guard case .reply(let fields) = gone else { return }
    #expect(fields as? [String: String] == ["status": "unavailable"])
    day.answer(part, 401)
    let store = WatchMemory()
    guard case .ended = try await read(day, example, store) else {
      Issue.record("The sign-in ended")
      return
    }
    #expect(store.token == nil)
  }

  @Test func onlyAnUnreachableServerUsesThePhone() async throws {
    let (example, days) = try days()
    let day = try Day(example, days[0])
    day.fail("occurrences", URLError(.timedOut))
    let chores = try page(await read(day, example))
    #expect(chores.calendarAvailable == false && chores.chores?.count == 2)
    day.fail("lists", URLError(.timedOut))
    guard case .phone = try await read(day, example) else {
      Issue.record("The server cannot be reached")
      return
    }
    let answered = try Day(example, days[0])
    answered.fail("occurrences", URLError(.timedOut))
    answered.answer("lists", 403)
    let refused = try page(await read(answered, example))
    #expect(refused.calendarAvailable == false && refused.chores == nil)
  }
}
