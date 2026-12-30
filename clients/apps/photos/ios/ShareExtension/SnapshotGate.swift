import Foundation

/// An account as the app's snapshot lists it (`ShareSnapshot` in Dart, schema 1).
struct SnapshotAccount: Equatable {
  struct Album: Equatable {
    let id: String
    let name: String
    let seenAt: Date
  }

  let server: String
  let account: String
  let household: String?
  /// Opaque, non-secret name of this account's current sign-in; a new sign-in has another one.
  let signIn: String?
  let label: String
  let albums: [Album]
  /// The tag of the language chosen for the account; nil means the phone's.
  var language: String? = nil

  /// The same account, in the same household, under the same sign-in. The label and the albums are
  /// left out: the app refreshes them while a sheet is open, and that must not undo a share.
  func isSameSignIn(as other: SnapshotAccount) -> Bool {
    server == other.server && account == other.account && household == other.household
      && signIn == other.signIn
  }

  var hasHousehold: Bool { !(household?.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ?? true) }
}

/// Why the snapshot cannot be used: the sheet says "Sign in" for [noAccount] and "Open Stube Photos
/// once" for every other.
enum SnapshotRefusal: Equatable {
  /// There is no snapshot.
  case missing
  /// It cannot be read.
  case unreadable
  /// It is of a newer schema than this build knows.
  case newerSchema
  /// It is older than the freshness limit.
  case stale
  /// It lists no account: nobody is signed in.
  case noAccount
  /// It lists accounts, but none with a household (and a sign-in) yet.
  case noHousehold
}

/// What the snapshot says a share may go to.
struct UsableSnapshot: Equatable {
  /// Bumped by the app on every sign-in, sign-out, switch and household change.
  let generation: Int
  /// The accounts a share can go to, in the app's order.
  let accounts: [SnapshotAccount]
  /// The server and account the app had in front, if any of them is listed above.
  let active: (server: String, account: String)?

  static func == (a: UsableSnapshot, b: UsableSnapshot) -> Bool {
    a.generation == b.generation && a.accounts == b.accounts
      && a.active?.server == b.active?.server && a.active?.account == b.active?.account
  }
}

enum SnapshotReading: Equatable {
  case usable(UsableSnapshot)
  case refused(SnapshotRefusal)
}

/// Reads the snapshot file the app writes into the App Group folder and decides whether a share may
/// be taken (design D14). It touches nothing else and loads no shared item.
enum SnapshotGate {
  static let fileName = "share-snapshot.json"
  static let knownSchema = 1
  /// How old a snapshot may be and still be used.
  static let maxAge: TimeInterval = 30 * 24 * 60 * 60

  static func read(groupDirectory: URL?, now: Date) -> SnapshotReading {
    guard let groupDirectory else { return .refused(.missing) }
    let url = groupDirectory.appendingPathComponent(fileName)
    guard FileManager.default.fileExists(atPath: url.path) else { return .refused(.missing) }
    guard let data = try? Data(contentsOf: url) else { return .refused(.unreadable) }
    return read(data: data, now: now)
  }

  static func read(data: Data, now: Date) -> SnapshotReading {
    guard let document = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
      let schema = document["schema"] as? Int, schema >= 1
    else { return .refused(.unreadable) }
    if schema > knownSchema { return .refused(.newerSchema) }
    guard let updated = (document["updatedAt"] as? String).flatMap(parseDate),
      let generation = document["generation"] as? Int,
      let listed = document["accounts"] as? [[String: Any]]
    else { return .refused(.unreadable) }
    if now.timeIntervalSince(updated) > maxAge { return .refused(.stale) }
    var accounts: [SnapshotAccount] = []
    for entry in listed {
      guard let account = account(from: entry) else { return .refused(.unreadable) }
      accounts.append(account)
    }
    if accounts.isEmpty { return .refused(.noAccount) }
    let bound = accounts.filter { $0.hasHousehold && ($0.signIn?.isEmpty == false) }
    if bound.isEmpty { return .refused(.noHousehold) }
    var active: (server: String, account: String)?
    if let a = document["active"] as? [String: Any], let s = a["server"] as? String,
      let n = a["account"] as? String, bound.contains(where: { $0.server == s && $0.account == n })
    {
      active = (s, n)
    }
    return .usable(UsableSnapshot(generation: generation, accounts: bound, active: active))
  }

  private static func account(from entry: [String: Any]) -> SnapshotAccount? {
    guard let server = entry["server"] as? String, let account = entry["account"] as? String,
      let label = entry["label"] as? String, let albums = entry["albums"] as? [[String: Any]]
    else { return nil }
    var listed: [SnapshotAccount.Album] = []
    for album in albums {
      guard let id = album["id"] as? String, let name = album["name"] as? String,
        let seen = (album["seenAt"] as? String).flatMap(parseDate)
      else { return nil }
      listed.append(.init(id: id, name: name, seenAt: seen))
    }
    return SnapshotAccount(
      server: server, account: account, household: entry["household"] as? String,
      signIn: entry["signIn"] as? String, label: label, albums: listed,
      language: entry["language"] as? String)
  }

  private static func parseDate(_ text: String) -> Date? {
    let precise = ISO8601DateFormatter()
    precise.formatOptions = [.withInternetDateTime, .withFractionalSeconds]
    if let date = precise.date(from: text) { return date }
    return ISO8601DateFormatter().date(from: text)
  }
}
