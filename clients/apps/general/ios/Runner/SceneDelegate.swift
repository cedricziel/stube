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
    AuthenticationActivityRouter.forwardUnlessClaimed(
      userActivity,
      handle: AuthenticationMethodHandler.shared.handleUserActivity,
      forward: { self.forwardToFlutter(scene, activity: $0) }
    )
  }

  private func forwardToFlutter(_ scene: UIScene, activity: NSUserActivity) {
    super.scene(scene, continue: activity)
  }
}

enum AuthenticationActivityRouter {
  static func forwardUnlessClaimed(
    _ activity: NSUserActivity,
    handle: (NSUserActivity) -> Bool,
    forward: (NSUserActivity) -> Void
  ) {
    guard !handle(activity) else {
      return
    }
    forward(activity)
  }
}
