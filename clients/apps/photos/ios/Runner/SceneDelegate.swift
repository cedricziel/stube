import Flutter
import UIKit

class SceneDelegate: FlutterSceneDelegate {
  override func scene(_ scene: UIScene, continue userActivity: NSUserActivity) {
    if AuthenticationMethodHandler.shared.handleUserActivity(userActivity) {
      return
    }
    let application = UIApplication.shared
    _ = application.delegate?.application?(
      application,
      continue: userActivity,
      restorationHandler: { _ in }
    )
  }
}
