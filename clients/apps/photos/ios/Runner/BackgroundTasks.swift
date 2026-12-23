import BackgroundTasks
import Flutter
import Foundation

/// The two task identifiers of the backup (mobile-apps D8, task 16.1). Both are in the Info.plist's
/// `BGTaskSchedulerPermittedIdentifiers`; no other background mode is used.
enum BackgroundTaskIdentifiers {
  /// A short, opportunistic look for new photos.
  static let refresh = "dev.stube.photos.refresh"
  /// Longer work that the system runs while the phone is idle, on the charger or not as the policy says.
  static let backup = "dev.stube.photos.backup"
  static let all = [refresh, backup]
}

/// The requests the app makes of the system.
enum BackgroundTaskPlan {
  /// The earliest the refresh may run after a request, an hour: the system decides the real time.
  static let refreshDelay: TimeInterval = 3600

  static func refresh(now: Date) -> BGAppRefreshTaskRequest {
    let request = BGAppRefreshTaskRequest(identifier: BackgroundTaskIdentifiers.refresh)
    request.earliestBeginDate = now.addingTimeInterval(refreshDelay)
    return request
  }

  /// [requiresExternalPower] follows the policy's "only while charging".
  static func backup(requiresExternalPower: Bool) -> BGProcessingTaskRequest {
    let request = BGProcessingTaskRequest(identifier: BackgroundTaskIdentifiers.backup)
    request.requiresNetworkConnectivity = true
    request.requiresExternalPower = requiresExternalPower
    return request
  }
}

/// What the center needs of a `BGTask`, so a test can bring its own.
protocol BackgroundTaskHandle: AnyObject {
  var identifier: String { get }
  var expirationHandler: (() -> Void)? { get set }
  func setTaskCompleted(success: Bool)
}

extension BGTask: BackgroundTaskHandle {}

/// What the center needs of `BGTaskScheduler`.
protocol BackgroundTaskScheduling {
  func submit(_ request: BGTaskRequest) throws
  func cancelAll()
}

extension BGTaskScheduler: BackgroundTaskScheduling {
  func cancelAll() { cancelAllTaskRequests() }
}

/// Holds the system's tasks while Dart works on them (D8). A task that the system starts reaches Dart as
/// a `launch` call once Dart has said it is `ready`; Dart answers with `finished`; the system's
/// expiry reaches Dart as `expire` and, after a short grace, completes the task as failed by itself.
/// The center decides nothing about the backup: it carries three words between the system and Dart.
final class BackgroundTaskCenter {
  static let shared = BackgroundTaskCenter()

  private let scheduler: BackgroundTaskScheduling
  private let graceSeconds: TimeInterval
  private let now: () -> Date
  private let after: (TimeInterval, @escaping () -> Void) -> Void

  private var active: [String: BackgroundTaskHandle] = [:]
  private var waiting: [String] = []
  private var dartReady = false

  /// Sends a call to Dart: set while a Dart side is listening.
  var sink: ((String, [String: Any]) -> Void)?
  /// Called when a task arrives and no Dart side is ready: the host starts one (a headless engine).
  var needsEngine: (() -> Void)?
  /// Called when no task is left: the host lets its headless engine go.
  var onIdle: (() -> Void)?

  init(
    scheduler: BackgroundTaskScheduling = BGTaskScheduler.shared, graceSeconds: TimeInterval = 5,
    now: @escaping () -> Date = Date.init,
    after: @escaping (TimeInterval, @escaping () -> Void) -> Void = { delay, work in
      DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
    }
  ) {
    self.scheduler = scheduler
    self.graceSeconds = graceSeconds
    self.now = now
    self.after = after
  }

  /// Registers the system's handlers. The system requires it before the app finishes launching.
  func registerHandlers() {
    for identifier in BackgroundTaskIdentifiers.all {
      BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: .main) { [weak self] task in
        self?.handle(task)
      }
    }
  }

  /// The system started [task].
  func handle(_ task: BackgroundTaskHandle) {
    // A task of the same identifier that is still here is over for the system.
    if let older = active[task.identifier] { older.setTaskCompleted(success: false) }
    active[task.identifier] = task
    task.expirationHandler = { [weak self, weak task] in
      guard let self, let task else { return }
      self.expire(task)
    }
    if dartReady {
      send(task.identifier)
    } else {
      waiting.append(task.identifier)
      needsEngine?()
    }
  }

  /// Dart is listening: every task that came before it is delivered, once.
  func dartIsReady() {
    dartReady = true
    let pending = waiting
    waiting = []
    for identifier in pending where active[identifier] != nil { send(identifier) }
  }

  /// The Dart side is gone (its engine was destroyed): the next task starts another.
  func dartIsGone() {
    dartReady = false
    sink = nil
  }

  /// Dart finished [identifier].
  func finished(identifier: String, success: Bool) {
    guard let task = active.removeValue(forKey: identifier) else { return }
    waiting.removeAll { $0 == identifier }
    task.setTaskCompleted(success: success)
    if active.isEmpty { onIdle?() }
  }

  /// Asks the system for the next refresh and backup runs. A request that cannot be made (the
  /// person turned Background App Refresh off) is not an error to the app: the system just will not run it.
  func schedule(requiresExternalPower: Bool) {
    scheduler.cancelAll()
    try? scheduler.submit(BackgroundTaskPlan.refresh(now: now()))
    try? scheduler.submit(BackgroundTaskPlan.backup(requiresExternalPower: requiresExternalPower))
  }

  /// Takes the requests back (the person turned automatic backup off).
  func cancelScheduled() { scheduler.cancelAll() }

  private func send(_ identifier: String) {
    sink?("launch", ["identifier": identifier])
  }

  private func expire(_ task: BackgroundTaskHandle) {
    let identifier = task.identifier
    guard active[identifier] === task else { return }
    sink?("expire", ["identifier": identifier])
    after(graceSeconds) { [weak self] in
      guard let self, self.active[identifier] === task else { return }
      self.active.removeValue(forKey: identifier)
      task.setTaskCompleted(success: false)
      if self.active.isEmpty { self.onIdle?() }
    }
  }
}

/// The channel Dart reaches the center through, on any engine.
enum BackgroundTasksChannel {
  static let name = "dev.stube.photos/background_tasks"

  static func register(messenger: FlutterBinaryMessenger, center: BackgroundTaskCenter = .shared) {
    let channel = FlutterMethodChannel(name: name, binaryMessenger: messenger)
    channel.setMethodCallHandler { call, result in
      let arguments = call.arguments as? [String: Any]
      switch call.method {
      case "ready":
        center.sink = { method, arguments in channel.invokeMethod(method, arguments: arguments) }
        center.dartIsReady()
        result(nil)
      case "finished":
        center.finished(
          identifier: arguments?["identifier"] as? String ?? "",
          success: arguments?["success"] as? Bool ?? false)
        result(nil)
      case "schedule":
        center.schedule(requiresExternalPower: arguments?["requiresExternalPower"] as? Bool ?? false)
        result(nil)
      case "cancel":
        center.cancelScheduled()
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
  }
}

/// A Flutter engine without a screen, for a task that the system starts while no window exists. It runs
/// Dart's `backgroundBackupMain` and is let go once no task is left.
final class BackgroundEngineHost {
  private var engine: FlutterEngine?

  /// Starts the engine if there is none. [register] puts the app's plugins on it.
  func start(register: (FlutterEngine) -> Void) {
    guard engine == nil else { return }
    let made = FlutterEngine(
      name: "dev.stube.photos.background", project: nil, allowHeadlessExecution: true)
    guard
      made.run(
        withEntrypoint: "backgroundBackupMain", libraryURI: "package:photos/background_main.dart")
    else { return }
    register(made)
    BackgroundTasksChannel.register(messenger: made.binaryMessenger)
    engine = made
  }

  func stop() {
    BackgroundTaskCenter.shared.dartIsGone()
    engine?.destroyContext()
    engine = nil
  }
}
