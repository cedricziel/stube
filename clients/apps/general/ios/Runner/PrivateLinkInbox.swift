#if os(macOS)
  import FlutterMacOS
#else
  import Flutter
#endif
import Foundation

/// Holds the newest `dev.stube.general:` link, or `/app/…` universal link, the system handed to
/// the app until Dart is listening (mobile-apps tasks 26.1d and 26.1f).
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

  /// The longest `/app/…` link Dart reads (`UniversalLink.maxLength`).
  static let universalMaxLength = 4096

  private var pending: String?
  private var deliver: ((String) -> Void)?

  /// Hands the `dev.stube.general:` link to Dart. Dart calls `ready` when it listens and gets the
  /// link that arrived first; later links come as `link` calls. The link is a string and is never
  /// logged here (mobile-apps task 26.1d).
  func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.general/private_link",
      binaryMessenger: messenger
    )
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "ready", let self else {
        result(FlutterMethodNotImplemented)
        return
      }
      let waiting = self.attach { link in
        channel.invokeMethod("link", arguments: link)
      }
      result(waiting)
    }
  }

  /// Claims `url` when it uses this app's private-use scheme, so no other handler sees it, and
  /// passes it on, or keeps it until [attach]. Returns false for any other URL.
  @discardableResult
  func accept(_ url: URL) -> Bool {
    guard url.scheme?.lowercased() == Self.scheme else {
      return false
    }
    hold(url.absoluteString, limit: Self.maxLength)
    return true
  }

  /// Claims `url` when it is a `https://<host>/app/…` link the system handed over for a domain the
  /// app is associated with (mobile-apps task 26.1f): no sign-in in it, no other port, and a path
  /// that starts with `/app/` as written, so an encoded separator never passes for one. Anything
  /// else is left to its next handler. A claimed link is delivered like a private-use one; Dart
  /// decides whether it opens in Files or goes to the browser.
  @discardableResult
  func acceptUniversal(_ url: URL) -> Bool {
    guard
      let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
      parts.scheme?.lowercased() == "https",
      let host = parts.host,
      !host.isEmpty,
      parts.user == nil,
      parts.password == nil,
      parts.port == nil || parts.port == 443,
      parts.percentEncodedPath == "/app" || parts.percentEncodedPath.hasPrefix("/app/")
    else {
      return false
    }
    hold(url.absoluteString, limit: Self.universalMaxLength)
    return true
  }

  /// Takes the address of a page the person continues from another device through Handoff. It is
  /// delivered as the private-use link for that address, so Dart checks both alike.
  func acceptPage(_ url: URL) {
    guard
      let encoded = url.absoluteString.addingPercentEncoding(withAllowedCharacters: Self.unreserved)
    else {
      return
    }
    hold("\(Self.scheme):/open?url=\(encoded)", limit: Self.maxLength)
  }

  private static let unreserved = CharacterSet(
    charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~"
  )

  private func hold(_ text: String, limit: Int) {
    guard text.utf8.count <= limit else {
      return
    }
    if let deliver {
      deliver(text)
    } else {
      pending = text
    }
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

/// Claims the universal link of a web-browsing activity for the inbox (task 26.1f).
enum UniversalLinkRouter {
  /// True when `activity` carried a `/app/…` link on an associated domain and the inbox took it,
  /// so it must not reach Flutter as a route as well. The sign-in callback is not a `/app/` path
  /// and is claimed before this runs.
  static func claim(_ activity: NSUserActivity, inbox: PrivateLinkInbox) -> Bool {
    guard
      activity.activityType == NSUserActivityTypeBrowsingWeb,
      let url = activity.webpageURL
    else {
      return false
    }
    return inbox.acceptUniversal(url)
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
