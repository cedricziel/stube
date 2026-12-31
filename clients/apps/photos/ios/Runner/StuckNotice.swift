import Flutter
import UIKit
import UserNotifications

/// "Backup is stuck" (mobile-apps A42). Dart decides when and words it; this hands iOS a local
/// notification with a time trigger, which the system delivers whether or not the app runs.
enum StuckNoticeChannel {
  static let identifier = "dev.stube.photos.stuck"

  @discardableResult
  static func register(messenger: FlutterBinaryMessenger) -> FlutterMethodChannel {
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
      case "takeTap":
        result(StuckNoticeTap.shared.take())
      case "showSettings":
        if let url = URL(string: UIApplication.openSettingsURLString) {
          UIApplication.shared.open(url)
        }
        result(true)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    return channel
  }
}

/// A tap on the notice, kept until Dart asks: the tap may be what launches the app. It has no
/// `willPresent`, so iOS shows nothing while the app is in front.
final class StuckNoticeTap: NSObject, UNUserNotificationCenterDelegate {
  static let shared = StuckNoticeTap()

  /// The channel of the window's engine, told of a tap while Dart runs.
  var window: FlutterMethodChannel?
  private var tapped = false

  func take() -> Bool {
    defer { tapped = false }
    return tapped
  }

  func userNotificationCenter(
    _ center: UNUserNotificationCenter,
    didReceive response: UNNotificationResponse,
    withCompletionHandler completionHandler: @escaping () -> Void
  ) {
    DispatchQueue.main.async {
      if response.notification.request.identifier == StuckNoticeChannel.identifier,
        response.actionIdentifier == UNNotificationDefaultActionIdentifier
      {
        self.tapped = true
        self.window?.invokeMethod("tapped", arguments: nil)
      }
      completionHandler()
    }
  }
}
