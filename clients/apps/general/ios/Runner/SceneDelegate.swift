import Flutter
import UIKit

class SceneDelegate: FlutterSceneDelegate {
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
