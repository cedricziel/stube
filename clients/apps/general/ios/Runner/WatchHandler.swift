import Flutter
import UIKit
import WatchConnectivity

final class WatchHandler: NSObject, WCSessionDelegate {
  private var bridge = ShoppingBridge()
  private var pendingInvalidation = false
  private var channel: FlutterMethodChannel?
  private let session = WCSession.default

  func register(_ messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "dev.stube.general/watch", binaryMessenger: messenger)
    channel?.setMethodCallHandler { [weak self] call, result in
      guard call.method == "invalidate" else {
        result(FlutterMethodNotImplemented)
        return
      }
      self?.invalidate()
      result(nil)
    }
    NotificationCenter.default.addObserver(
      self, selector: #selector(clockChanged(_:)), name: UIApplication.significantTimeChangeNotification,
      object: nil)
    session.delegate = self
    session.activate()
  }

  @objc private func clockChanged(_ notification: Notification) {
    if paired && session.isReachable { session.sendMessage(["clockChanged": true], replyHandler: nil) }
  }

  private var paired: Bool {
    session.activationState == .activated && session.isPaired && session.isWatchAppInstalled
  }

  private func invalidate() {
    bridge.invalidate()
    pendingInvalidation = true
    deliverInvalidation()
  }

  private func deliverInvalidation() {
    if pendingInvalidation && paired {
      pendingInvalidation = false
      let event = ["invalidate": bridge.generation.uuidString]
      try? session.updateApplicationContext(event)
      if session.isReachable { session.sendMessage(event, replyHandler: nil) }
    }
  }

  func session(
    _ session: WCSession, didReceiveMessage message: [String: Any],
    replyHandler: @escaping ([String: Any]) -> Void
  ) {
    DispatchQueue.main.async {
      let sent = self.bridge.forward(message, paired: self.paired) { arguments, generation in
        self.channel?.invokeMethod("shopping", arguments: arguments) { value in
          replyHandler(self.bridge.reply(value, generation: generation, paired: self.paired))
        }
      }
      if !sent { replyHandler(["status": "reset"]) }
    }
  }

  func sessionDidBecomeInactive(_ session: WCSession) {
    DispatchQueue.main.async { self.invalidate() }
  }

  func sessionDidDeactivate(_ session: WCSession) {
    DispatchQueue.main.async {
      self.invalidate()
      session.activate()
    }
  }

  func sessionWatchStateDidChange(_ session: WCSession) {
    DispatchQueue.main.async { if !self.paired { self.invalidate() } }
  }

  func session(
    _ session: WCSession, activationDidCompleteWith activationState: WCSessionActivationState,
    error: Error?
  ) {
    DispatchQueue.main.async { self.deliverInvalidation() }
  }
}
