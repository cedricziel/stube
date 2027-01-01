import Foundation
import StubeAPI

/// Reads and changes shared lists on the server, by the same rules as Hub
/// (`lib/watch_shopping.dart`).
struct DirectLists {
  enum Answer {
    /// The server's answer, with the fields that the phone would send.
    case reply([String: Any])
    /// The server cannot be reached and got no change, so the phone has to answer.
    case phone
    /// The Watch has no sign-in any more.
    case ended
  }

  /// Stands for the phone's handle, which these pages do not have.
  private static let context = "server"

  let signIn: WatchSignIn

  func read(_ list: String?, at now: Date) async -> Answer {
    await answer(Shopping.Request(context: nil, list: list, direct: true), at: now)
  }

  /// A change whose result is unknown is `unavailable`, never `phone`.
  func answer(_ request: Shopping.Request, at now: Date) async -> Answer {
    var sent = request.repeated
    let answer = await ask(request, at: now, sent: &sent)
    return await signIn.isGone() ? .ended : answer
  }

  private func ask(_ request: Shopping.Request, at now: Date, sent: inout Bool) async -> Answer {
    do {
      do {
        return .reply(try await page(request, at: now, fresh: false, sent: &sent))
      } catch let error as StubeResponseError where error.status == 401 {
        return .reply(try await page(request, at: now, fresh: true, sent: &sent))
      }
    } catch let error as StubeResponseError {
      switch error.status {
      case 401:
        try? await signIn.forget()
        return .ended
      case 403, 404: return .reply(["status": "denied"])
      // An addition has no revision. For it a 409 says that its first copy still runs.
      case 409 where request.change != nil, 412 where request.change != nil:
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
    _ request: Shopping.Request, at now: Date, fresh: Bool, sent: inout Bool
  ) async throws -> [String: Any] {
    let client = try await signIn.client(fresh: fresh)
    guard let member = try await signIn.stored() else { throw WatchSignIn.Failure.ended }
    let lists = try await all {
      let page = try await client.listTaskLists(cursor: $0)
      return (page.items, page.nextCursor)
    }.filter { $0.kind == "shared" }
    let selected = request.list ?? (lists.first { $0.legacy == "shopping" } ?? lists.first)?.id
    guard let selected else {
      return try fields(member, lists, selected: nil, items: [], chores: [], at: now)
    }
    guard lists.contains(where: { $0.id == selected }) else { return ["status": "denied"] }
    if let refusal = try await change(request, in: selected, client, sent: &sent) {
      return ["status": refusal]
    }
    async let items = items(selected, client)
    async let chores = all {
      let page = try await client.listChores(listId: selected, cursor: $0)
      return (page.items, page.nextCursor)
    }
    return try await fields(
      member, lists, selected: selected, items: items, chores: chores, at: now)
  }

  private func items(_ list: String, _ client: StubeClient) async throws -> [ShoppingItem] {
    try await all {
      let page = try await client.listShopping(listId: list, cursor: $0)
      return (page.items, page.nextCursor)
    }
  }

  /// Does what the request asks for. Returns what stands against it, before anything is sent.
  private func change(
    _ request: Shopping.Request, in list: String, _ client: StubeClient, sent: inout Bool
  ) async throws -> String? {
    let call: URLRequest
    if let addition = request.addition {
      guard Shopping.Addition.valid(addition.label) else { return "denied" }
      call = try client.addShoppingItemRequest(
        body: AddShoppingItem(label: addition.label, listId: list), key: addition.key)
    } else if let change = request.change {
      guard let item = try await items(list, client).first(where: { $0.id == change.item })
      else { return "denied" }
      // After a lost reply the item may already have changed. The server knows the key.
      guard sent || item.revision == change.revision && item.checked != change.checked
      else { return "conflict" }
      call = try client.setShoppingCheckedRequest(
        id: change.item,
        body: SetShoppingChecked(checked: change.checked, revision: Int64(change.revision)),
        key: change.key)
    } else {
      return nil
    }
    let before = sent
    sent = true
    do {
      let status = try await signIn.change(call)
      guard (200...201).contains(status) else { throw StubeResponseError(status: status) }
      return nil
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

  private func fields(
    _ signIn: StoredWatchSignIn, _ lists: [TaskList], selected: String?, items: [ShoppingItem],
    chores: [WeeklyChore], at now: Date
  ) throws -> [String: Any] {
    let today = now.formatted(Date.ISO8601FormatStyle(timeZone: .current).year().month().day())
    let page = Shopping.Page(
      context: Self.context, household: signIn.name,
      lists: lists.map { .init(id: $0.id, name: $0.name, legacy: $0.legacy) },
      selected: selected,
      items: items.map {
        .init(
          id: $0.id, label: $0.label, checked: $0.checked, revision: Int(clamping: $0.revision))
      },
      event: nil, zone: nil, calendarAvailable: nil, today: today, next: nil,
      chores: chores.map { chore in
        let repeats = chore.repeatsOnPhone == true
        let due = chore.assignee == signIn.account && chore.dueOn <= today
        return .init(
          id: chore.id, title: chore.title, dueOn: chore.dueOn,
          list: due && !repeats ? selected : nil, repeatsOnPhone: repeats ? true : nil)
      }, member: signIn.member)
    let encoded = try JSONSerialization.jsonObject(with: JSONEncoder().encode(page))
    guard var fields = encoded as? [String: Any] else { return ["status": "unavailable"] }
    fields["status"] = "ok"
    return fields
  }
}
