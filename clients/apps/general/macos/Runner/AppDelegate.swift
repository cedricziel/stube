import Cocoa
import FlutterMacOS

@main
class AppDelegate: FlutterAppDelegate {
  override func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
    return true
  }

  /// Takes a page the person continues from another device, also when that started Hub.
  override func application(
    _ application: NSApplication,
    continue userActivity: NSUserActivity,
    restorationHandler: @escaping ([any NSUserActivityRestoring]) -> Void
  ) -> Bool {
    PageHandoff.claim(userActivity, inbox: .shared)
  }

  /// Takes a link of Hub's own kind, such as from **Open in Hub** in Finder, also when that
  /// started Hub.
  override func application(_ application: NSApplication, open urls: [URL]) {
    let others = urls.filter { !PrivateLinkInbox.shared.accept($0) }
    if !others.isEmpty { super.application(application, open: others) }
  }

  override func applicationSupportsSecureRestorableState(_ app: NSApplication) -> Bool {
    return true
  }
}
