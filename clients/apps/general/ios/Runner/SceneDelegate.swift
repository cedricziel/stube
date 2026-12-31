import Flutter
import UIKit

class SceneDelegate: FlutterSceneDelegate {
  /// A cold start by a `dev.stube.general:` link carries it in the connection options, not in
  /// `openURLContexts`.
  override func scene(
    _ scene: UIScene,
    willConnectTo session: UISceneSession,
    options connectionOptions: UIScene.ConnectionOptions
  ) {
    super.scene(scene, willConnectTo: session, options: connectionOptions)
    _ = PrivateLinkRouter.route(
      Array(connectionOptions.urlContexts),
      url: { $0.url },
      inbox: .shared
    )
    // A cold start by a universal link carries it here and does not call `continue` afterwards.
    for activity in connectionOptions.userActivities {
      _ = Self.claimedByHub(activity)
    }
  }

  /// A page from another device is Hub's own; a web-browsing activity only when it is a `/app/…`
  /// link for the inbox.
  static func claimedByHub(_ activity: NSUserActivity) -> Bool {
    PageHandoff.claim(activity, inbox: .shared)
      || UniversalLinkRouter.claim(activity, inbox: .shared)
  }

  /// The private-use scheme is Hub's own; Flutter's deep linking is off (`Info.plist`), so a link
  /// is never turned into a route. Anything else this delegate may receive stays with Flutter.
  override func scene(_ scene: UIScene, openURLContexts URLContexts: Set<UIOpenURLContext>) {
    let rest = PrivateLinkRouter.route(Array(URLContexts), url: { $0.url }, inbox: .shared)
    guard !rest.isEmpty else {
      return
    }
    super.scene(scene, openURLContexts: Set(rest))
  }

  override func scene(_ scene: UIScene, continue userActivity: NSUserActivity) {
    guard !Self.claimedByHub(userActivity) else {
      return
    }
    super.scene(scene, continue: userActivity)
  }
}
