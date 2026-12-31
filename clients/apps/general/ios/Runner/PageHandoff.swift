#if os(macOS)
  import FlutterMacOS
#else
  import Flutter
#endif
import Foundation

/// Hub's side of Handoff: offers the open page to the person's other devices and claims a page
/// they continue here. The activity carries the page's web address and nothing else.
final class PageHandoff {
  static let shared = PageHandoff()

  /// Listed under `NSUserActivityTypes` in `Info.plist`.
  static let activityType = "dev.stube.general.page"

  private(set) var activity: NSUserActivity?

  func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.general/handoff",
      binaryMessenger: messenger
    )
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "offer" else {
        result(FlutterMethodNotImplemented)
        return
      }
      self?.offer((call.arguments as? String).flatMap(URL.init(string:)))
      result(nil)
    }
  }

  /// Offers `page` instead of the page before it, or nothing when it is not a web address.
  func offer(_ page: URL?) {
    activity?.invalidate()
    activity = nil
    // Any other scheme makes `webpageURL` raise an exception.
    guard let page, ["https", "http"].contains(page.scheme?.lowercased()) else {
      return
    }
    let next = NSUserActivity(activityType: Self.activityType)
    next.webpageURL = page
    next.isEligibleForHandoff = true
    next.isEligibleForSearch = false
    #if os(iOS)
      next.isEligibleForPrediction = false
    #endif
    next.isEligibleForPublicIndexing = false
    next.becomeCurrent()
    activity = next
  }

  /// True when `activity` is a page from another device, which the inbox then holds.
  static func claim(_ activity: NSUserActivity, inbox: PrivateLinkInbox) -> Bool {
    guard activity.activityType == activityType else {
      return false
    }
    if let page = activity.webpageURL {
      inbox.acceptPage(page)
    }
    return true
  }
}
