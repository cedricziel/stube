import Foundation
import UIKit

/// The language the sheet speaks: the one the person chose for the account, else the phone's.
enum ShareForm: Equatable {
  case english, german, germanFormal

  static func of(tag: String?, preferred: [String]) -> ShareForm {
    switch tag {
    case "en": return .english
    case "de": return .german
    case "de-x-formal": return .germanFormal
    default: break
    }
    for language in preferred {
      if language.hasPrefix("de") { return .german }
      if language.hasPrefix("en") { return .english }
    }
    return .english
  }
}

/// Every word the sheet shows, in English and German. A line ending in `// flutter` or
/// `// flutter de` is copied literally from the app's own share sheet (`lib/texts/share_words.dart`
/// and `share_words_de.dart`); `share_sheet_strings_test.dart` fails when they drift apart.
/// Interpolations stand for the same placeholder on both sides.
enum ShareStrings {
  /// Set by the sheet's model, which redraws the sheet when it changes.
  static var form = ShareForm.english

  private static func say(_ english: String, _ du: String, _ sie: String? = nil) -> String {
    switch form {
    case .english: return english
    case .german: return du
    case .germanFormal: return sie ?? du
    }
  }

  /// What the person calls the device in their hand, as the app's own sheet does.
  private static var device: String {
    UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
  }

  static var title: String {
    say(
      "Add to Stube Photos",  // flutter
      "Zu Stube Photos hinzufügen"  // flutter de
    )
  }
  static var cancel: String {
    say(
      "Cancel",  // flutter
      "Abbrechen"  // flutter de
    )
  }
  static var close: String {
    say(
      "Close",  // flutter
      "Schließen"  // flutter de
    )
  }
  static var add: String {
    say(
      "Add",  // flutter
      "Hinzufügen"  // flutter de
    )
  }
  static var adding: String {
    say(
      "Adding",  // flutter
      "Wird hinzugefügt"  // flutter de
    )
  }
  static var addTo: String {
    say(
      "Add to",  // flutter
      "Hinzufügen zu"  // flutter de
    )
  }
  static var done: String {
    say(
      "Done",
      "Fertig"
    )
  }
  static var back: String {
    say(
      "Back",
      "Zurück"
    )
  }
  static var choose: String {
    say(
      "Choose…",
      "Auswählen…"
    )
  }
  static var libraryOnly: String {
    say(
      "Library only",  // flutter
      "Nur in die Mediathek"  // flutter de
    )
  }
  static var libraryOnlyDetail: String {
    say(
      "Added to your library, in no album.",  // flutter
      "Kommt in deine Mediathek, in kein Album.",  // flutter de
      "Kommt in Ihre Mediathek, in kein Album."  // flutter de
    )
  }
  static var chooseAccount: String {
    say(
      "Choose the account to add these to.",  // flutter
      "Wähle das Konto, zu dem sie hinzugefügt werden.",  // flutter de
      "Wählen Sie das Konto, zu dem sie hinzugefügt werden."  // flutter de
    )
  }
  static var signInFirst: String {
    say(
      "Sign in to Stube Photos first.",  // flutter
      "Melde dich zuerst bei Stube Photos an.",  // flutter de
      "Melden Sie sich zuerst bei Stube Photos an."  // flutter de
    )
  }

  static var account: String {
    say(
      "Account",
      "Konto"
    )
  }
  static var destination: String {
    say(
      "Destination",
      "Ziel"
    )
  }
  static var albumsHeading: String {
    say(
      "Albums as last seen in Stube Photos",
      "Alben, wie zuletzt in Stube Photos gesehen"
    )
  }
  static var noAlbums: String {
    say(
      "No albums seen yet. Open Stube Photos to refresh the list.",
      "Noch keine Alben gesehen. Öffne Stube Photos, um die Liste zu aktualisieren.",
      "Noch keine Alben gesehen. Öffnen Sie Stube Photos, um die Liste zu aktualisieren."
    )
  }
  static var albumAsk: String {
    say(
      "They go to your library first. Stube Photos asks who may see this album before adding them.",
      "Sie kommen zuerst in deine Mediathek. Stube Photos fragt nach, wer dieses Album sehen darf, bevor sie hinzugefügt werden.",
      "Sie kommen zuerst in Ihre Mediathek. Stube Photos fragt nach, wer dieses Album sehen darf, bevor sie hinzugefügt werden."
    )
  }
  static var footer: String {
    say(
      "Stube Photos uploads these when you open it on Wi-Fi.",
      "Stube Photos lädt sie hoch, wenn du es im WLAN öffnest.",
      "Stube Photos lädt sie hoch, wenn Sie es im WLAN öffnen."
    )
  }
  static var keepOpen: String {
    say(
      "Keep this open until it's done.",
      "Lass das geöffnet, bis es fertig ist.",
      "Lassen Sie das geöffnet, bis es fertig ist."
    )
  }

  /// "2 photos are not uploaded yet. Open Stube Photos to start the upload."
  static func notUploaded(_ counts: String, total: Int) -> String {
    say(
      "\(counts) \(total == 1 ? "is" : "are") not uploaded yet. Open Stube Photos to start the upload.",
      "\(counts) \(total == 1 ? "ist" : "sind") noch nicht hochgeladen. Öffne Stube Photos, um das Hochladen zu starten.",
      "\(counts) \(total == 1 ? "ist" : "sind") noch nicht hochgeladen. Öffnen Sie Stube Photos, um das Hochladen zu starten."
    )
  }

  static var nothingToAdd: String {
    say(
      "Nothing here can be added. Stube Photos takes photos and videos.",
      "Hier lässt sich nichts hinzufügen. Stube Photos nimmt Fotos und Videos an."
    )
  }
  static var signInThenShare: String {
    say(
      "Open Stube Photos, sign in, then share again.",
      "Öffne Stube Photos, melde dich an und teile dann noch einmal.",
      "Öffnen Sie Stube Photos, melden Sie sich an und teilen Sie dann noch einmal."
    )
  }
  static var openOnce: String {
    say(
      "Open Stube Photos once, then share again.",
      "Öffne Stube Photos einmal und teile dann noch einmal.",
      "Öffnen Sie Stube Photos einmal und teilen Sie dann noch einmal."
    )
  }
  static var accountsChanged: String {
    say(
      "Your accounts changed. Share again.",
      "Deine Konten haben sich geändert. Teile noch einmal.",
      "Ihre Konten haben sich geändert. Teilen Sie noch einmal."
    )
  }
  static var cannotSave: String {
    say(
      "Couldn't save this share. Try again.",
      "Das ließ sich nicht speichern. Versuche es noch einmal.",
      "Das ließ sich nicht speichern. Versuchen Sie es noch einmal."
    )
  }

  static func preparing(_ done: Int, of total: Int) -> String {
    say("Preparing \(done + 1) of \(total)…", "\(done + 1) von \(total) wird vorbereitet…")
  }

  /// "3 photos", "1 video", "1 photo and 1 video".
  static func counts(photos: Int, videos: Int) -> String {
    func part(_ n: Int, _ one: String, _ many: String) -> String { n == 1 ? "1 \(one)" : "\(n) \(many)" }
    let photo = part(photos, say("photo", "Foto"), say("photos", "Fotos"))
    let video = part(videos, say("video", "Video"), say("videos", "Videos"))
    switch (photos, videos) {
    case (0, 0): return say("No photos or videos", "Keine Fotos oder Videos")
    case (_, 0): return photo
    case (0, _): return video
    default: return "\(photo) \(say("and", "und")) \(video)"
    }
  }

  /// A size as the system writes it, with German's comma and word where German is spoken.
  static func size(_ bytes: Int64) -> String {
    let text = ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file)
    guard form != .english else { return text }
    return text.replacingOccurrences(of: ".", with: ",")
      .replacingOccurrences(of: "bytes", with: "Byte")
  }

  /// At most three names, then "and N more".
  static func listed(_ names: [String]) -> String {
    let shown = 3
    if names.count <= shown { return names.joined(separator: ", ") }
    let first = names.prefix(shown).joined(separator: ", ")
    let more = names.count - shown
    return say(
      "\(first) and \(more) more",
      "\(first) und \(more) weitere"  // flutter de
    )
  }

  static func notMedia(_ names: [String]) -> String {
    // The stored name of an item that had none stays as it is; only the sheet words it.
    let list = listed(names.map { $0 == "Unnamed item" ? say("Unnamed item", "Objekt ohne Namen") : $0 })
    let n = names.count
    return n == 1
      ? say(
        "1 item is not a photo or video and was left out: \(list)",  // flutter
        "1 Objekt ist kein Foto oder Video und wurde ausgelassen: \(list)"  // flutter de
      )
      : say(
        "\(n) items are not photos or videos and were left out: \(list)",  // flutter
        "\(n) Objekte sind keine Fotos oder Videos und wurden ausgelassen: \(list)"  // flutter de
      )
  }

  static func couldNotRead(_ names: [String]) -> String {
    let list = listed(names)
    let n = names.count
    return n == 1
      ? say(
        "1 item could not be read and was left out: \(list)",
        "1 Objekt konnte nicht gelesen werden und wurde ausgelassen: \(list)"  // flutter de
      )
      : say(
        "\(n) items could not be read and were left out: \(list)",
        "\(n) Objekte konnten nicht gelesen werden und wurden ausgelassen: \(list)"  // flutter de
      )
  }

  static func couldNotStore(_ names: [String]) -> String {
    let list = listed(names)
    let n = names.count
    return n == 1
      ? say(
        "1 item could not be saved and was left out: \(list)",
        "1 Objekt konnte nicht gespeichert werden und wurde ausgelassen: \(list)"
      )
      : say(
        "\(n) items could not be saved and were left out: \(list)",
        "\(n) Objekte konnten nicht gespeichert werden und wurden ausgelassen: \(list)"
      )
  }

  static func overTotal(_ names: [String]) -> String {
    let list = listed(names)
    let n = names.count
    return n == 1
      ? say(
        "1 item would pass the 5 GB that may wait to upload and was left out: \(list)",
        "1 Objekt würde die 5 GB überschreiten, die auf das Hochladen warten dürfen, und wurde ausgelassen: \(list)"
      )
      : say(
        "\(n) items would pass the 5 GB that may wait to upload and were left out: \(list)",
        "\(n) Objekte würden die 5 GB überschreiten, die auf das Hochladen warten dürfen, und wurden ausgelassen: \(list)"
      )
  }

  static func overCap(_ n: Int) -> String {
    n == 1
      ? say(
        "1 more item is over the limit for one share and was left out.",  // flutter
        "1 weiteres Objekt wurde ausgelassen, weil es für ein Mal zu viele sind."  // flutter de
      )
      : say(
        "\(n) more items are over the limit for one share and were left out.",  // flutter
        "\(n) weitere Objekte wurden ausgelassen, weil es für ein Mal zu viele sind."  // flutter de
      )
  }

  static func noSpace(_ names: [String]) -> String {
    let list = listed(names)
    let n = names.count
    return n == 1
      ? say(
        "Not enough space on this \(device) for 1 item: \(list)",  // flutter
        "Nicht genug Speicher auf diesem \(device) für 1 Objekt: \(list)"  // flutter de
      )
      : say(
        "Not enough space on this \(device) for \(n) items: \(list)",  // flutter
        "Nicht genug Speicher auf diesem \(device) für \(n) Objekte: \(list)"  // flutter de
      )
  }
}
