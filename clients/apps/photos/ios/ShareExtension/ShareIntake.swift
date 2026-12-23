import Foundation

/// The first step of a share: the gate. The snapshot is read, and only if it allows the share are the
/// providers looked at, and then only by their type identifiers; nothing is copied and no provider is
/// asked for a file here.
struct ShareIntake {
  /// The App Group folder, or nil where the group is not in the build's entitlements.
  let group: URL?
  var now: () -> Date = Date.init

  /// The App Group this extension and the app share.
  static let groupIdentifier = "group.dev.stube.photos"

  enum Outcome {
    /// The snapshot does not allow a share: nothing was loaded or copied.
    case refused(SnapshotRefusal)
    /// The share may go on, for the accounts of [snapshot], with [plan] to copy.
    case ready(UsableSnapshot, ItemPlanner.Plan)
  }

  func begin(providers: [SharedProvider]) async -> Outcome {
    switch SnapshotGate.read(groupDirectory: group, now: now()) {
    case .refused(let reason):
      return .refused(reason)
    case .usable(let snapshot):
      return .ready(snapshot, ItemPlanner.plan(providers))
    }
  }

  /// The snapshot again, for the check at confirmation.
  func reread() -> SnapshotReading { SnapshotGate.read(groupDirectory: group, now: now()) }

  static func systemGroup() -> URL? {
    FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: groupIdentifier)
  }
}
