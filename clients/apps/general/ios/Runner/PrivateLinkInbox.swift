import Foundation

/// Holds the newest `dev.stube.general:` link the system handed to the app until Dart is
/// listening (mobile-apps task 26.1d).
///
/// The inbox decides nothing about the link: Dart refuses everything but
/// `dev.stube.general:/open?url=<web URL>` and checks the web URL against the signed-in server.
/// This class only keeps a link that arrives before the engine is up (a cold start) and hands it
/// over once, so it is neither lost nor delivered twice. It never logs, fetches or reads the
/// link. Call it from the main thread only: UIKit and Flutter's channels both run there.
final class PrivateLinkInbox {
  static let shared = PrivateLinkInbox()

  static let scheme = "dev.stube.general"

  /// Longer than any link Hub opens; a longer one is claimed and dropped. This is the longest
  /// wrapper Dart reads (`PrivateLink.maxLength`: the fixed head and 2048 characters, each as a
  /// three-byte `%XX` escape), so what Dart would refuse for length never reaches it.
  static let maxLength = 6172

  private var pending: String?
  private var deliver: ((String) -> Void)?

  /// Claims `url` when it uses this app's private-use scheme, so no other handler sees it, and
  /// passes it on, or keeps it until [attach]. Returns false for any other URL.
  @discardableResult
  func accept(_ url: URL) -> Bool {
    guard url.scheme?.lowercased() == Self.scheme else {
      return false
    }
    let text = url.absoluteString
    guard text.utf8.count <= Self.maxLength else {
      return true
    }
    if let deliver {
      deliver(text)
    } else {
      pending = text
    }
    return true
  }

  /// Starts delivering to `deliver` and returns the link that waited, if any. Dart calls this
  /// whenever it starts listening, so a restarted engine takes over from the old one.
  func attach(_ deliver: @escaping (String) -> Void) -> String? {
    self.deliver = deliver
    defer { pending = nil }
    return pending
  }

  /// Stops delivering; later links wait for the next [attach].
  func detach() {
    deliver = nil
  }
}

/// Splits the URLs of one system delivery into the private-use links the inbox claims and the
/// rest, which the Flutter scene delegate may still handle.
enum PrivateLinkRouter {
  static func route<Item>(
    _ items: [Item],
    url: (Item) -> URL,
    inbox: PrivateLinkInbox
  ) -> [Item] {
    items.filter { !inbox.accept(url($0)) }
  }
}
