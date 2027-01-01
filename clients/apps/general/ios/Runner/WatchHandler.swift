import Flutter
import UIKit
import WatchConnectivity

final class WatchHandler: NSObject, WCSessionDelegate {
  private var bridge = ShoppingBridge()
  private var pendingInvalidation = false
  private var channel: FlutterMethodChannel?
  private let session = WCSession.default
  /// What waits until the system says which Watch is paired.
  private var waiting: [() -> Void] = []

  func register(_ messenger: FlutterBinaryMessenger) {
    channel = FlutterMethodChannel(name: "dev.stube.general/watch", binaryMessenger: messenger)
    channel?.setMethodCallHandler { [weak self] call, result in
      let arguments = call.arguments as? [String: String] ?? [:]
      switch call.method {
      case "invalidate":
        self?.invalidate()
        result(nil)
      case "directState": self?.whenActivated { result(self?.directState) }
      case "directOn": self?.whenActivated { self?.directOn(arguments, result) }
      case "directOff": self?.whenActivated { self?.directOff(result) }
      default: result(FlutterMethodNotImplemented)
      }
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

  private func whenActivated(_ work: @escaping () -> Void) {
    if session.activationState == .activated { work() } else { waiting.append(work) }
  }

  /// What the Watch last reported about its own sign-in. The system keeps that.
  private var directState: [String: Any] {
    guard paired else { return ["status": "unavailable"] }
    let owner = session.receivedApplicationContext["direct"] as? [String: String] ?? [:]
    var state: [String: Any] = owner
    state["status"] = owner.isEmpty ? "off" : "on"
    state["reachable"] = session.isReachable
    return state
  }

  /// Hands the Watch a code that works once. It is never kept in the system's context.
  private func directOn(_ offer: [String: String], _ result: @escaping FlutterResult) {
    guard paired, session.isReachable else {
      result("unreachable")
      return
    }
    var context = session.applicationContext
    if context.removeValue(forKey: "directOff") != nil {
      try? session.updateApplicationContext(context)
    }
    ask(["directOn": offer], result)
  }

  /// A Watch out of reach gets this from the system once it is back.
  private func directOff(_ result: @escaping FlutterResult) {
    guard paired else {
      result("off")
      return
    }
    let event = ["directOff": UUID().uuidString]
    try? session.updateApplicationContext(session.applicationContext.merging(event) { $1 })
    if session.isReachable { ask(event, result) } else { result("unreachable") }
  }

  private func ask(_ message: [String: Any], _ result: @escaping FlutterResult) {
    session.sendMessage(message) { reply in
      DispatchQueue.main.async { result(reply["status"] as? String) }
    } errorHandler: { error in
      // Any other error can mean that only the answer got lost.
      let unsent = (error as? WCError)?.code == .notReachable
      DispatchQueue.main.async { result(unsent ? "unreachable" : "unanswered") }
    }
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
      try? session.updateApplicationContext(session.applicationContext.merging(event) { $1 })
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
    DispatchQueue.main.async {
      self.deliverInvalidation()
      self.waiting.forEach { $0() }
      self.waiting = []
    }
  }
}
