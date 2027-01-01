import Foundation
import StubeAPI

/// Reads and changes shared lists and their weekly tasks on the server, and reads Today, by the
/// same rules as Hub (`lib/watch_shopping.dart`, `watch_chores.dart` and `watch_today.dart`).
struct DirectLists {
  enum Answer {
    /// The server's answer, with the fields that the phone would send.
    case reply([String: Any])
    /// The server cannot be reached and got no change, so the phone has to answer.
    case phone
    /// The Watch has no sign-in any more.
    case ended
  }

  /// Stands against a change before anything is sent, or against a part of Today.
  private struct Refusal: Error { let status: String }

  /// Stands for the phone's handle, which these pages do not have.
  private static let context = "server"

  let signIn: WatchSignIn

  func read(_ list: String?, at now: Date, in zone: TimeZone = .current) async -> Answer {
    await answer(Shopping.Request(context: nil, list: list, direct: true), at: now, in: zone)
  }

  /// A change whose result is unknown is `unavailable`, never `phone`.
  func answer(
    _ request: Shopping.Request, at now: Date, in zone: TimeZone = .current
  ) async -> Answer {
    var sent = request.repeated
    let answer = await ask(request, at: now, in: zone, sent: &sent)
    return await signIn.isGone() ? .ended : answer
  }

  private func ask(
    _ request: Shopping.Request, at now: Date, in zone: TimeZone, sent: inout Bool
  ) async -> Answer {
    // An addition has no revision, and the due date that was shown stays good for a retry. For
    // both a 409 may say that the first copy still runs. A new decision would get a new key.
    let asksAgain = request.change != nil || request.completion != nil && !request.repeated
    do {
      do {
        return .reply(try await page(request, at: now, in: zone, fresh: false, sent: &sent))
      } catch let error as StubeResponseError where error.status == 401 {
        return .reply(try await page(request, at: now, in: zone, fresh: true, sent: &sent))
      }
    } catch let refusal as Refusal {
      return .reply(["status": refusal.status])
    } catch let error as StubeResponseError {
      switch error.status {
      case 401:
        try? await signIn.forget()
        return .ended
      case 403, 404: return .reply(["status": "denied"])
      case 409 where asksAgain, 412 where asksAgain:
        return .reply(["status": "conflict"])
      default: return .reply(["status": "unavailable"])
      }
    } catch WatchSignIn.Failure.ended {
      return .ended
    } catch where !sent && (error is URLError || error is WatchKeychain.Failure) {
      return .phone
    } catch {
      return .reply(["status": "unavailable"])
    }
  }

  private func page(
    _ request: Shopping.Request, at now: Date, in zone: TimeZone, fresh: Bool, sent: inout Bool
  ) async throws -> [String: Any] {
    let client = try await signIn.client(fresh: fresh)
    guard let member = try await signIn.stored() else { throw WatchSignIn.Failure.ended }
    let today = now.formatted(Date.ISO8601FormatStyle(timeZone: zone).year().month().day())
    if request.list == Shopping.todayRoute {
      return try fields(await day(for: member, at: now, in: zone, client))
    }
    let lists = try await shared(client)
    let assigned = request.list == Shopping.assigned
    let selected = request.list ?? (lists.first { $0.legacy == "shopping" } ?? lists.first)?.id
    guard selected == nil || assigned || lists.contains(where: { $0.id == selected })
    else { throw Refusal(status: "denied") }

    var next: String?
    if let completion = request.completion {
      guard assigned || completion.source == selected,
        lists.contains(where: { $0.id == completion.source })
      else { throw Refusal(status: "denied") }
      next = try await complete(completion, for: member.account, by: today, client, sent: &sent)
    } else if let selected {
      try await change(request, in: selected, client, sent: &sent)
    }

    var items: [ShoppingItem] = []
    var rows: [Shopping.Page.Chore] = []
    if assigned {
      rows = try await due(lists, for: member.account, by: today, client)
        .map { row($0.chore, in: $0.list, for: member.account, by: today) }
    } else if let selected {
      async let shopping = self.items(selected, client)
      async let chores = self.chores(selected, client)
      items = try await shopping
      rows = try await chores.map { row($0, in: selected, for: member.account, by: today) }
    }
    let page = Shopping.Page(
      context: Self.context, household: member.name,
      lists: lists.map { .init(id: $0.id, name: $0.name, legacy: $0.legacy) },
      selected: selected,
      items: items.map {
        .init(
          id: $0.id, label: $0.label, checked: $0.checked, revision: Int(clamping: $0.revision))
      },
      event: nil, zone: nil, calendarAvailable: nil, today: today, next: next, chores: rows,
      member: member.member)
    return try fields(page)
  }

  /// The weekly tasks and the calendar of one day. Each may be missing without the other.
  private func day(
    for member: StoredWatchSignIn, at now: Date, in zone: TimeZone, _ client: StubeClient
  ) async throws -> Shopping.Page {
    let window = ShoppingBridge.todayWindow(at: now, zone: zone)
    guard let today = window["from"], let end = window["to"] else {
      throw Refusal(status: "unavailable")
    }
    async let tasks = part {
      try await due(shared(client), for: member.account, by: today, client).map {
        Shopping.Page.Chore(
          id: $0.chore.id, title: $0.chore.title, dueOn: $0.chore.dueOn, list: $0.list,
          repeatsOnPhone: nil)
      }
    }
    async let calendar = part { try await event(from: today, to: end, at: now, in: zone, client) }
    let (chores, event) = try await (tasks, calendar)
    if case .failure(let lost as URLError) = chores, case .failure(is URLError) = event {
      throw lost
    }
    var available = false
    if case .success = event { available = true }
    return Shopping.Page(
      context: Self.context, household: member.name, lists: [], selected: Shopping.todayRoute,
      items: [], event: try? event.get(), zone: zone.identifier,
      calendarAvailable: available, today: today, chores: try? chores.get(),
      member: member.member)
  }

  /// A part that cannot be read stays missing. It never counts as empty.
  private func part<Part: Sendable>(
    _ read: @Sendable () async throws -> Part
  ) async throws -> Result<Part, any Error> {
    do {
      return .success(try await read())
    } catch let error as StubeResponseError where [401, 410].contains(error.status) {
      throw error
    } catch {
      return .failure(error)
    }
  }

  /// The next one that starts today. Without `shown`, the server would name hidden calendars too.
  private func event(
    from today: String, to end: String, at now: Date, in zone: TimeZone, _ client: StubeClient
  ) async throws -> Shopping.Page.Event? {
    var cursor: String?
    repeat {
      let page = try await client.listCalendarOccurrences(
        from: today, to: end, timeZone: zone.identifier, shown: true, cursor: cursor)
      guard !page.incomplete else { throw Refusal(status: "unavailable") }
      for event in page.items where event.cancelled != true {
        if event.allDay { continue }
        guard !event.tooOften else { throw Refusal(status: "unavailable") }
        // Hub compares whole seconds.
        guard event.start.hasPrefix(today + "T"),
          try Date(event.start, strategy: .iso8601).timeIntervalSince(now) > -1
        else { continue }
        return .init(title: event.title, start: event.start)
      }
      cursor = page.nextCursor
    } while cursor != nil
    return nil
  }

  private func shared(_ client: StubeClient) async throws -> [TaskList] {
    try await all {
      let page = try await client.listTaskLists(cursor: $0)
      return (page.items, page.nextCursor)
    }.filter { $0.kind == "shared" }
  }

  private func items(_ list: String, _ client: StubeClient) async throws -> [ShoppingItem] {
    try await all {
      let page = try await client.listShopping(listId: list, cursor: $0)
      return (page.items, page.nextCursor)
    }
  }

  private func chores(_ list: String, _ client: StubeClient) async throws -> [WeeklyChore] {
    try await all {
      let page = try await client.listChores(listId: list, cursor: $0)
      return (page.items, page.nextCursor)
    }
  }

  private func isDue(_ chore: WeeklyChore, for account: String, by today: String) -> Bool {
    chore.assignee == account && chore.dueOn <= today
  }

  /// Names its list only if it can be completed here.
  private func row(
    _ chore: WeeklyChore, in list: String, for account: String, by today: String
  ) -> Shopping.Page.Chore {
    let repeats = chore.repeatsOnPhone == true
    return .init(
      id: chore.id, title: chore.title, dueOn: chore.dueOn,
      list: isDue(chore, for: account, by: today) && !repeats ? list : nil,
      repeatsOnPhone: repeats ? true : nil)
  }

  /// This member's weekly tasks of all `lists`, oldest first, each with its list.
  private func due(
    _ lists: [TaskList], for account: String, by today: String, _ client: StubeClient
  ) async throws -> [(chore: WeeklyChore, list: String)] {
    try await withThrowingTaskGroup(of: (Int, [WeeklyChore]).self) { group in
      for (place, list) in lists.enumerated() {
        group.addTask { (place, try await chores(list.id, client)) }
      }
      return try await group.reduce(into: []) { $0.append($1) }
        .sorted { $0.0 < $1.0 }
        .flatMap { place, chores in chores.map { ($0, lists[place].id) } }
        .filter { isDue($0.0, for: account, by: today) }
        .sorted { $0.0.dueOn < $1.0.dueOn }
    }
  }

  /// Completes the date that was shown, and returns the next one. The server moves the date only
  /// from that one, so a retry never completes the week after it.
  private func complete(
    _ completion: Shopping.Completion, for account: String, by today: String,
    _ client: StubeClient, sent: inout Bool
  ) async throws -> String? {
    guard let chore = try await chores(completion.source, client)
      .first(where: { $0.id == completion.chore }), chore.assignee == account
    else { throw Refusal(status: "denied") }
    // After a lost reply the date may already have moved. The server knows the key.
    guard sent || chore.dueOn == completion.due && chore.dueOn <= today
    else { throw Refusal(status: "conflict") }
    let call = try client.completeChoreRequest(
      id: chore.id, body: CompleteChore(dueOn: completion.due, takeOver: false),
      key: completion.key)
    let answer = try await send(call, sent: &sent)
    return try? JSONDecoder().decode(WeeklyChore.self, from: answer).dueOn
  }

  /// Adds or ticks off what the request names, if anything.
  private func change(
    _ request: Shopping.Request, in list: String, _ client: StubeClient, sent: inout Bool
  ) async throws {
    let call: URLRequest
    if let addition = request.addition {
      guard Shopping.Addition.valid(addition.label) else { throw Refusal(status: "denied") }
      call = try client.addShoppingItemRequest(
        body: AddShoppingItem(label: addition.label, listId: list), key: addition.key)
    } else if let change = request.change {
      guard let item = try await items(list, client).first(where: { $0.id == change.item })
      else { throw Refusal(status: "denied") }
      // After a lost reply the item may already have changed. The server knows the key.
      guard sent || item.revision == change.revision && item.checked != change.checked
      else { throw Refusal(status: "conflict") }
      call = try client.setShoppingCheckedRequest(
        id: change.item,
        body: SetShoppingChecked(checked: change.checked, revision: Int64(change.revision)),
        key: change.key)
    } else {
      return
    }
    _ = try await send(call, sent: &sent)
  }

  private func send(_ call: URLRequest, sent: inout Bool) async throws -> Data {
    let before = sent
    sent = true
    do {
      let (data, status) = try await signIn.change(call)
      guard (200...201).contains(status) else { throw StubeResponseError(status: status) }
      return data
    } catch let error as WatchSignIn.Unsent {
      sent = before
      throw error.cause
    }
  }

  private func all<Row>(
    _ page: (String?) async throws -> ([Row], String?)
  ) async throws -> [Row] {
    var (rows, next) = try await page(nil)
    while let cursor = next {
      let more = try await page(cursor)
      rows += more.0
      next = more.1
    }
    return rows
  }

  private func fields(_ page: Shopping.Page) throws -> [String: Any] {
    let encoded = try JSONSerialization.jsonObject(with: JSONEncoder().encode(page))
    guard var fields = encoded as? [String: Any] else { return ["status": "unavailable"] }
    fields["status"] = "ok"
    return fields
  }
}
