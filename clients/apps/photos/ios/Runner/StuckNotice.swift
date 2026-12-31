import Flutter
import UIKit
import UserNotifications

/// "Backup is stuck" (mobile-apps A42). Dart decides when and words it; this hands iOS a local
/// notification with a time trigger, which the system delivers whether or not the app runs.
enum StuckNoticeChannel {
  static let identifier = "dev.stube.photos.stuck"

  static func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.photos/stuck_notice", binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      let center = UNUserNotificationCenter.current()
      let reply: (Any?) -> Void = { value in DispatchQueue.main.async { result(value) } }
      switch call.method {
      case "allowed":
        center.getNotificationSettings { settings in
          let status = settings.authorizationStatus
          reply(status == .authorized || status == .provisional)
        }
      case "ask":
        center.requestAuthorization(options: [.alert]) { granted, _ in reply(granted) }
      case "schedule":
        guard let arguments = call.arguments as? [String: Any],
          let seconds = arguments["delaySeconds"] as? Int,
          let title = arguments["title"] as? String,
          let body = arguments["body"] as? String
        else {
          result(FlutterMethodNotImplemented)
          return
        }
        let content = UNMutableNotificationContent()
        content.title = title
        content.body = body
        // A trigger takes no time that is not ahead.
        let trigger = UNTimeIntervalNotificationTrigger(
          timeInterval: TimeInterval(max(seconds, 1)), repeats: false)
        // The same identifier takes the place of a pending one.
        center.add(
          UNNotificationRequest(identifier: identifier, content: content, trigger: trigger)
        ) { error in
          reply(
            error == nil
              ? nil : FlutterError(code: "schedule_failed", message: nil, details: nil))
        }
      case "cancel":
        center.removePendingNotificationRequests(withIdentifiers: [identifier])
        center.removeDeliveredNotifications(withIdentifiers: [identifier])
        result(true)
      case "showSettings":
        if let url = URL(string: UIApplication.openSettingsURLString) {
          UIApplication.shared.open(url)
        }
        result(true)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }
}
