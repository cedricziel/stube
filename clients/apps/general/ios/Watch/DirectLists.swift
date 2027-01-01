import Foundation
import StubeAPI

/// Reads shared lists from the server, by the same rules as Hub (`lib/watch_shopping.dart`).
struct DirectLists {
  enum Answer {
    /// The server's answer, with the fields that the phone would send.
    case reply([String: Any])
    /// The server cannot be reached, so the phone has to answer.
    case phone
    /// The Watch has no sign-in any more.
    case ended
  }

  /// Stands for the phone's handle, which these pages do not have.
  private static let context = "server"

  let signIn: WatchSignIn

  func read(_ list: String?, at now: Date) async -> Answer {
    do {
      do {
        return .reply(try await page(list, at: now, fresh: false))
      } catch let error as StubeResponseError where error.status == 401 {
        return .reply(try await page(list, at: now, fresh: true))
      }
    } catch let error as StubeResponseError {
      switch error.status {
      case 401:
        try? await signIn.forget()
        return .ended
      case 403, 404: return .reply(["status": "denied"])
      default: return .reply(["status": "unavailable"])
      }
    } catch WatchSignIn.Failure.ended {
      return .ended
    } catch is URLError, is WatchKeychain.Failure {
      return .phone
    } catch {
      return .reply(["status": "unavailable"])
    }
  }

  private func page(_ list: String?, at now: Date, fresh: Bool) async throws -> [String: Any] {
    let client = try await signIn.client(fresh: fresh)
    guard let member = try await signIn.stored() else { throw WatchSignIn.Failure.ended }
    let lists = try await all {
      let page = try await client.listTaskLists(cursor: $0)
      return (page.items, page.nextCursor)
    }.filter { $0.kind == "shared" }
    let selected = list ?? (lists.first { $0.legacy == "shopping" } ?? lists.first)?.id
    guard let selected else {
      return try fields(member, lists, selected: nil, items: [], chores: [], at: now)
    }
    guard lists.contains(where: { $0.id == selected }) else { return ["status": "denied"] }
    async let items = all {
      let page = try await client.listShopping(listId: selected, cursor: $0)
      return (page.items, page.nextCursor)
    }
    async let chores = all {
      let page = try await client.listChores(listId: selected, cursor: $0)
      return (page.items, page.nextCursor)
    }
    return try await fields(
      member, lists, selected: selected, items: items, chores: chores, at: now)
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
