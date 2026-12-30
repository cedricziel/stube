import Foundation
import UIKit

/// Every word the sheet shows. A line ending in `// flutter` is copied literally from the app's own
/// share sheet (`lib/import/share_sheet.dart`); `share_sheet_strings_test.dart` fails when the two
/// drift apart. Interpolations stand for the same placeholder on both sides.
enum ShareStrings {
  /// What the person calls the device in their hand, as the app's own sheet does.
  private static var device: String {
    UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
  }

  static let title = "Add to Stube Photos"  // flutter
  static let cancel = "Cancel"  // flutter
  static let close = "Close"  // flutter
  static let add = "Add"  // flutter
  static let adding = "Adding"  // flutter
  static let addTo = "Add to"  // flutter
  static let done = "Done"
  static let libraryOnly = "Library only"  // flutter
  static let libraryOnlyDetail = "Added to your library, in no album."  // flutter
  static let chooseAccount = "Choose the account to add these to."  // flutter
  static let signInFirst = "Sign in to Stube Photos first."  // flutter

  static let account = "Account"
  static let destination = "Destination"
  static let albumsHeading = "Albums as last seen in Stube Photos"
  static let noAlbums = "No albums seen yet. Open Stube Photos to refresh the list."
  static let albumAsk =
    "They go to your library first. Stube Photos asks who may see this album before adding them."
  static let footer = "Stube Photos uploads these when you open it on Wi-Fi."
  static let keepOpen = "Keep this open until it's done."
  /// "2 photos are not uploaded yet. Open Stube Photos to start the upload."
  static func notUploaded(_ counts: String, total: Int) -> String {
    "\(counts) \(total == 1 ? "is" : "are") not uploaded yet. Open Stube Photos to start the upload."
  }

  static let nothingToAdd = "Nothing here can be added. Stube Photos takes photos and videos."
  static let signInThenShare = "Open Stube Photos, sign in, then share again."
  static let openOnce = "Open Stube Photos once, then share again."
  static let accountsChanged = "Your accounts changed. Share again."
  static let cannotSave = "Couldn't save this share. Try again."

  static func preparing(_ done: Int, of total: Int) -> String {
    "Preparing \(done + 1) of \(total)…"
  }

  /// "3 photos", "1 video", "1 photo and 1 video".
  static func counts(photos: Int, videos: Int) -> String {
    func part(_ n: Int, _ one: String, _ many: String) -> String { n == 1 ? "1 \(one)" : "\(n) \(many)" }
    switch (photos, videos) {
    case (0, 0): return "No photos or videos"
    case (_, 0): return part(photos, "photo", "photos")
    case (0, _): return part(videos, "video", "videos")
    default: return "\(part(photos, "photo", "photos")) and \(part(videos, "video", "videos"))"
    }
  }

  /// At most three names, then "and N more".
  static func listed(_ names: [String]) -> String {
    let shown = 3
    if names.count <= shown { return names.joined(separator: ", ") }
    return "\(names.prefix(shown).joined(separator: ", ")) and \(names.count - shown) more"
  }

  static func notMedia(_ names: [String]) -> String {
    let list = listed(names)
    let n = names.count
    return n == 1
      ? "1 item is not a photo or video and was left out: \(list)"  // flutter
      : "\(n) items are not photos or videos and were left out: \(list)"  // flutter
  }

  static func couldNotRead(_ names: [String]) -> String {
    let list = listed(names)
    return names.count == 1
      ? "1 item could not be read and was left out: \(list)"
      : "\(names.count) items could not be read and were left out: \(list)"
  }

  static func couldNotStore(_ names: [String]) -> String {
    let list = listed(names)
    return names.count == 1
      ? "1 item could not be saved and was left out: \(list)"
      : "\(names.count) items could not be saved and were left out: \(list)"
  }

  static func overTotal(_ names: [String]) -> String {
    let list = listed(names)
    return names.count == 1
      ? "1 item would pass the 5 GB that may wait to upload and was left out: \(list)"
      : "\(names.count) items would pass the 5 GB that may wait to upload and were left out: \(list)"
  }

  static func overCap(_ n: Int) -> String {
    n == 1
      ? "1 more item is over the limit for one share and was left out."  // flutter
      : "\(n) more items are over the limit for one share and were left out."  // flutter
  }

  static func noSpace(_ names: [String]) -> String {
    let list = listed(names)
    let n = names.count
    return n == 1
      ? "Not enough space on this \(device) for 1 item: \(list)"  // flutter
      : "Not enough space on this \(device) for \(n) items: \(list)"  // flutter
  }
}
