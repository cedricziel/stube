import Foundation

/// Whose lists these are. Pages from the phone do not name the server.
struct Member: Codable, Equatable {
  var server: String?
  let household, account: String

  func matches(_ other: Member) -> Bool {
    household == other.household && account == other.account
      && (other.server == nil || server == other.server)
  }
}

/// The shared list opened last, in one file, for when nothing can be reached.
struct StoredList {
  static let lifetime: TimeInterval = 4 * 60 * 60

  private struct Content: Codable {
    let member: Member
    let updated: Date
    let page: Shopping.Page
  }

  let file: URL
  /// Who signed in on this Watch. Nil also while the Keychain is locked.
  var member: Member?

  /// Deletes what must not be shown any more. A locked file stays.
  func read(at now: Date) -> (page: Shopping.Page, updated: Date)? {
    guard let member, let data = try? Data(contentsOf: file) else { return nil }
    guard let content = try? JSONDecoder().decode(Content.self, from: data),
      content.member == member,
      (0..<Self.lifetime).contains(now.timeIntervalSince(content.updated))
    else {
      delete()
      return nil
    }
    return (content.page, content.updated)
  }

  func save(_ page: Shopping.Page, at now: Date) {
    guard let member else { return }
    let list = Shopping.Page(
      context: "stored", household: page.household,
      lists: page.lists.filter { $0.id == page.selected }, selected: page.selected,
      items: page.items, event: nil, zone: nil, calendarAvailable: nil, today: nil)
    do {
      try FileManager.default.createDirectory(
        at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
      try JSONEncoder().encode(Content(member: member, updated: now, page: list))
        .write(to: file, options: [.atomic, .completeFileProtection])
      var (file, values) = (file, URLResourceValues())
      values.isExcludedFromBackup = true
      try file.setResourceValues(values)
    } catch {
      delete()
    }
  }

  func delete() { try? FileManager.default.removeItem(at: file) }
}
