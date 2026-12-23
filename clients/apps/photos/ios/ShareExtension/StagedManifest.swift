import Foundation

/// The phases of a staged batch, as the app's `StagingPhase` names them.
enum StagingPhase: String {
  case staging
  case unconfirmed
  case confirmed
}

/// What the person chose, as the app's `ConfirmedChoices` stores it. The extension cannot know an
/// album's audience, so it never records an acknowledgement; the app asks (design D7).
struct ConfirmedChoices: Equatable {
  var albumId: String?
  /// The snapshot lists only the person's own albums.
  var albumRole: String? { albumId == nil ? nil : "owner" }
  /// The extension offers no mobile-data choice: uploads are Wi-Fi only.
  var cellular: Bool { false }
}

/// One staged file as `manifest.json` records it.
struct StagedFile: Equatable {
  let id: String
  let displayName: String
  let mediaType: String
  let size: Int64
}

/// `manifest.json` of a batch. The layout and the keys are the app's (`StagingManifest` in Dart),
/// plus `origin` and `sign_in`, which only the extension writes: the app uses them to adopt a batch
/// only for the sign-in it was staged under.
struct StagedManifest {
  let batchId: String
  let server: String
  let account: String
  let phase: StagingPhase
  let createdAt: Date
  var confirmedAt: Date?
  let householdId: String
  let signIn: String
  var choices: ConfirmedChoices?
  var items: [StagedFile]

  /// The owner marker: `<server-key>/<account-key>`, the form of epoch 0. The app rewrites it for
  /// its own epoch when it takes the batch over.
  var owner: String { "\(StagingKey.of(server))/\(StagingKey.of(account))" }

  func withPhase(_ phase: StagingPhase) -> StagedManifest {
    StagedManifest(
      batchId: batchId, server: server, account: account, phase: phase, createdAt: createdAt,
      confirmedAt: confirmedAt, householdId: householdId, signIn: signIn, choices: choices,
      items: items)
  }

  func json() throws -> Data {
    func milliseconds(_ date: Date) -> Int64 { Int64((date.timeIntervalSince1970 * 1000).rounded()) }
    var document: [String: Any] = [
      "v": 1,
      "origin": "share-extension",
      "batch_id": batchId,
      "owner": owner,
      "phase": phase.rawValue,
      "created_at": milliseconds(createdAt),
      "confirmed_at": confirmedAt.map(milliseconds) ?? NSNull(),
      "household_id": householdId,
      "sign_in": signIn,
      "items": items.map { item in
        [
          "id": item.id, "part": "single", "group_id": NSNull(),
          "display_name": item.displayName, "media_type": item.mediaType, "size": item.size,
        ] as [String: Any]
      },
    ]
    if let choices {
      document["choices"] = [
        "album": choices.albumId ?? NSNull(),
        "role": choices.albumRole ?? NSNull(),
        "ack": NSNull(),
        "cellular": choices.cellular,
      ]
    }
    return try JSONSerialization.data(withJSONObject: document, options: [.sortedKeys, .withoutEscapingSlashes])
  }
}
