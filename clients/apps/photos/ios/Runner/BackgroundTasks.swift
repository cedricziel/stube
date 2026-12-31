import BackgroundTasks
import Flutter
import Foundation
import UIKit
import os

/// One log line per step of the background tasks, for the person who tests them on a simulator or a
/// phone attached to Xcode (`log stream --predicate 'subsystem == "dev.stube.photos"'`). Debug
/// builds only: in a release build the call does nothing and its text is never made. A line names
/// the step, the task's identifier and its start number, and a result; never an account, server,
/// item or file.
enum BackgroundLog {
  #if DEBUG
    private static let logger = Logger(subsystem: "dev.stube.photos", category: "background-tasks")
    static func line(_ message: @autoclosure () -> String) {
      let text = message()
      logger.info("\(text, privacy: .public)")
    }
  #else
    @inline(__always) static func line(_ message: @autoclosure () -> String) {}
  #endif
}

/// The two task identifiers of the backup (mobile-apps D8, task 16.1). Both are in the Info.plist's
/// `BGTaskSchedulerPermittedIdentifiers`; no other background mode is used.
enum BackgroundTaskIdentifiers {
  /// A short, opportunistic look for new photos.
  static let refresh = "dev.stube.photos.refresh"
  /// Longer work that the system runs while the phone is idle, on the charger or not as the policy says.
  static let backup = "dev.stube.photos.backup"
  /// Not a BGTask: the wake the system gives the app when a background upload session has something to
  /// deliver (`handleEventsForBackgroundURLSession`). It is served like a task, with a short deadline.
  static let uploadEvents = "dev.stube.photos.upload-events"
  /// The identifiers of the app's background upload sessions start with this.
  static let uploadSessionPrefix = "dev.stube.photos.upload."
  /// The two the system schedules; only these are ever requested or cancelled.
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
  /// What Dart needs besides the identifier (the session of an upload wake).
  var details: [String: Any] { get }
  /// Seconds after which the center expires the task by itself, for a wake the system gives no
  /// expiry handler for; nil for a `BGTask`, which the system expires.
  var deadline: TimeInterval? { get }
}

extension BackgroundTaskHandle {
  var details: [String: Any] { [:] }
  var deadline: TimeInterval? { nil }
}

extension BGTask: BackgroundTaskHandle {}

/// The wake for a background upload session as a task: it is over when Dart has recorded what the
/// session delivered, or after [deadline]. [onDone] says how, once: true when Dart finished it.
final class UploadEventsWake: BackgroundTaskHandle {
  /// iOS gives an app about 30 s; Dart is told to stop well before.
  static let deadlineSeconds: TimeInterval = 20

  let identifier = BackgroundTaskIdentifiers.uploadEvents
  var expirationHandler: (() -> Void)?
  let details: [String: Any]
  let deadline: TimeInterval? = UploadEventsWake.deadlineSeconds
  private var onDone: ((Bool) -> Void)?

  init(session: String, onDone: @escaping (Bool) -> Void) {
    details = ["session": session]
    self.onDone = onDone
  }

  func setTaskCompleted(success: Bool) {
    let done = onDone
    onDone = nil
    done?(success)
  }
}

/// What the center needs of `BGTaskScheduler`.
protocol BackgroundTaskScheduling {
  func submit(_ request: BGTaskRequest) throws
  func cancel(identifier: String)
}

extension BGTaskScheduler: BackgroundTaskScheduling {
  func cancel(identifier: String) { cancel(taskRequestWithIdentifier: identifier) }
}

/// Holds the system's tasks while Dart works on them (D8). A task that the system starts reaches Dart as
/// a `launch` call once Dart has said it is `ready`; Dart answers with `finished`; the system's
/// expiry reaches Dart as `expire` and, after a short grace, completes the task as failed by itself.
/// Every call carries the identifier and a number that is new for each start, so an answer from an
/// older run of the same identifier can never complete a newer task.
///
/// The center's state lives on the main thread; the system's expiry handler is moved there first.
final class BackgroundTaskCenter {
  static let shared = BackgroundTaskCenter()

  private struct Running {
    let task: BackgroundTaskHandle
    let launch: Int
  }

  /// How long the engine is kept for a run Dart is still unwinding. A run can wait on a token refresh,
  /// which holds the account's token lock for the whole request and gives up after 30 s (`TokenManager`),
  /// so the bound is that timeout plus time to release; a smaller one could destroy the engine under the
  /// lock, which then carries this process's pid and is never recovered while the process lives.
  static let defaultUnwindSeconds: TimeInterval = 40

  private let scheduler: BackgroundTaskScheduling
  private let graceSeconds: TimeInterval
  private let unwindSeconds: TimeInterval
  private let now: () -> Date
  private let after: (TimeInterval, @escaping () -> Void) -> Void
  private let onMain: (@escaping () -> Void) -> Void

  private var active: [String: Running] = [:]
  private var waiting: [Running] = []
  /// Runs the system has taken back (expired, or replaced by a newer start) that Dart was told about and
  /// has not answered yet, by launch number. Dart is still unwinding them: its run holds the backup lock
  /// until it has ended, so the engine is kept until the answer (or [unwindSeconds]), never destroyed
  /// under it. A lock left behind in a living process is held by our own pid and is never recovered.
  private var unwinding: [Int: String] = [:]
  private var dartReady = false
  private var launches = 0

  private var sinkOwner: AnyObject?
  /// Sends a call to Dart: set while a Dart side is listening.
  private(set) var sink: ((String, [String: Any]) -> Void)?
  /// Called when a task arrives and no Dart side is ready: the host starts one (a headless engine).
  var needsEngine: (() -> Void)?
  /// Called on a later turn of the main queue when no task is left: the host lets its headless engine go.
  var onIdle: (() -> Void)?

  init(
    scheduler: BackgroundTaskScheduling = BGTaskScheduler.shared, graceSeconds: TimeInterval = 5,
    unwindSeconds: TimeInterval = BackgroundTaskCenter.defaultUnwindSeconds,
    now: @escaping () -> Date = Date.init,
    after: @escaping (TimeInterval, @escaping () -> Void) -> Void = { delay, work in
      DispatchQueue.main.asyncAfter(deadline: .now() + delay, execute: work)
    },
    onMain: @escaping (@escaping () -> Void) -> Void = { work in
      if Thread.isMainThread { work() } else { DispatchQueue.main.async(execute: work) }
    }
  ) {
    self.scheduler = scheduler
    self.graceSeconds = graceSeconds
    self.unwindSeconds = unwindSeconds
    self.now = now
    self.after = after
    self.onMain = onMain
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
    launches += 1
    let running = Running(task: task, launch: launches)
    // A run of the same identifier that is still here is over for the system, and Dart is told to stop it.
    if let older = active[Self.slot(task)] {
      let wasSent = !waiting.contains { $0.launch == older.launch }
      waiting.removeAll { $0.launch == older.launch }
      sink?("expire", payload(older))
      if wasSent && sink != nil { keepUntilAnswered(older) }
      older.task.setTaskCompleted(success: false)
    }
    active[Self.slot(task)] = running
    // Apple does not say on which queue the expiry handler is called, so it hops to main itself.
    task.expirationHandler = { [weak self, weak task] in
      guard let self, let task else { return }
      self.onMain { self.expire(task, launch: running.launch) }
    }
    if let deadline = task.deadline {
      after(deadline) { [weak self, weak task] in
        guard let self, let task else { return }
        self.expire(task, launch: running.launch)
      }
    }
    if dartReady {
      send(running)
    } else {
      waiting.append(running)
      needsEngine?()
    }
  }

  /// The person asked for a run now ("Back up now"): every run that is going is told to stop at a file
  /// boundary and end with success, whatever its kind: a refresh or an upload wake can hold the run
  /// lock as well as the backup task. One that still waits for an engine is handed back at once
  /// (success, nothing done), so it cannot start in the middle of the person's run. True when there
  /// was any. A run that is told is not failed by a grace timer; the system's own expiry still applies.
  @discardableResult
  func yieldRuns() -> Bool {
    let runs = Array(active.values)
    for running in runs {
      if waiting.contains(where: { $0.launch == running.launch }) {
        waiting.removeAll { $0.launch == running.launch }
        active.removeValue(forKey: Self.slot(running.task))
        running.task.setTaskCompleted(success: true)
      } else if sink != nil {
        var payload = payload(running)
        payload["reason"] = "yield"
        sink?("expire", payload)
      }
    }
    if !runs.isEmpty { idleSoon() }
    return !runs.isEmpty
  }

  /// Dart, on the engine [owner], is listening: [sender] reaches it. Every task that came before is
  /// delivered, once.
  func dartIsReady(owner: AnyObject, via sender: @escaping (String, [String: Any]) -> Void) {
    sinkOwner = owner
    sink = sender
    dartReady = true
    let pending = waiting
    waiting = []
    for running in pending where isCurrent(running) { send(running) }
  }

  /// No Dart side could be started: every task that waits for one is handed back as failed.
  func engineFailed() {
    let pending = waiting
    waiting = []
    for running in pending where isCurrent(running) {
      active.removeValue(forKey: Self.slot(running.task))
      running.task.setTaskCompleted(success: false)
    }
    idleSoon()
  }

  /// The Dart side of the engine [owner] is gone (the engine was destroyed): the next task starts
  /// another. A call from an engine that is not the one listening changes nothing.
  func dartIsGone(owner: AnyObject) {
    guard sinkOwner === owner else { return }
    sinkOwner = nil
    dartReady = false
    sink = nil
    unwinding = [:]
  }

  /// Dart finished run [launch] of [identifier]. An answer for an older run does nothing.
  func finished(identifier: String, launch: Int, success: Bool) {
    if unwinding[launch] == identifier {
      BackgroundLog.line("finished \(identifier) #\(launch) after the task was taken back")
      unwinding.removeValue(forKey: launch)
      idleSoon()
      return
    }
    guard let running = active.values.first(where: { $0.launch == launch }),
      running.task.identifier == identifier
    else { return }
    BackgroundLog.line("finished \(identifier) #\(launch) success=\(success)")
    active.removeValue(forKey: Self.slot(running.task))
    waiting.removeAll { $0.launch == launch }
    running.task.setTaskCompleted(success: success)
    idleSoon()
  }

  /// Asks the system for the next refresh and backup runs, in place of the ones asked for before. Only
  /// these two requests are touched. Either wake can run backup, so try both independently.
  @discardableResult
  func schedule(requiresExternalPower: Bool) -> Bool {
    BackgroundLog.line("schedule requiresExternalPower=\(requiresExternalPower)")
    cancelScheduled()
    let refresh: Void? = try? scheduler.submit(BackgroundTaskPlan.refresh(now: now()))
    let backup: Void? = try? scheduler.submit(BackgroundTaskPlan.backup(requiresExternalPower: requiresExternalPower))
    return refresh != nil || backup != nil
  }

  /// Takes the two requests back (the person turned automatic backup off).
  func cancelScheduled() {
    BackgroundLog.line("cancel")
    for identifier in BackgroundTaskIdentifiers.all { scheduler.cancel(identifier: identifier) }
  }

  /// Two runs are the same run slot when they have the same identifier and, for an upload wake, the same
  /// session: wakes of two sessions go on side by side.
  private static func slot(_ task: BackgroundTaskHandle) -> String {
    task.identifier + "|" + (task.details["session"] as? String ?? "")
  }

  private func isCurrent(_ running: Running) -> Bool {
    active[Self.slot(running.task)]?.launch == running.launch
  }

  private func payload(_ running: Running) -> [String: Any] {
    var payload = running.task.details
    payload["identifier"] = running.task.identifier
    payload["launch"] = running.launch
    return payload
  }

  private func send(_ running: Running) {
    BackgroundLog.line("launch \(running.task.identifier) #\(running.launch)")
    sink?("launch", payload(running))
  }

  private func expire(_ task: BackgroundTaskHandle, launch: Int) {
    let slot = Self.slot(task)
    guard let running = active[slot], running.launch == launch else { return }
    BackgroundLog.line("expire \(task.identifier) #\(launch)")
    sink?("expire", payload(running))
    after(graceSeconds) { [weak self] in
      guard let self, let now = self.active[slot], now.launch == launch else { return }
      BackgroundLog.line("completed \(task.identifier) #\(launch) as failed after the grace")
      self.active.removeValue(forKey: slot)
      self.keepUntilAnswered(now)
      task.setTaskCompleted(success: false)
      self.idleSoon()
    }
  }

  /// Dart was told to stop [running] and has not said it did: the engine stays until it does, for at
  /// most [unwindSeconds] (a run that never ends cannot keep an engine for ever).
  private func keepUntilAnswered(_ running: Running) {
    guard sink != nil else { return }
    let launch = running.launch
    unwinding[launch] = running.task.identifier
    after(unwindSeconds) { [weak self] in
      guard let self, self.unwinding.removeValue(forKey: launch) != nil else { return }
      self.idleSoon()
    }
  }

  /// The host is told on a later turn of the main queue, so a channel call that ended the last task has
  /// been answered before an engine is destroyed, and only if no task came in the meantime.
  private func idleSoon() {
    after(0) { [weak self] in
      guard let self, self.active.isEmpty, self.unwinding.isEmpty else { return }
      self.onIdle?()
    }
  }
}

#if DEBUG
  /// A task the system did not start: a debug build started with `-stubeDebugTask backup|refresh`
  /// hands one to the center after `-stubeDebugTaskDelay <seconds>` (default 0), and expires it
  /// after `-stubeDebugTaskExpire <seconds>` more when that is given, so a whole run of the headless
  /// engine (the engine, the account, the hand-off, `finished`) can be tried on a simulator, where
  /// `BGTaskScheduler` does not run anything. It is not compiled into a release build.
  enum BackgroundTaskDebug {
    struct Request: Equatable {
      let identifier: String
      let delay: TimeInterval
      let expireAfter: TimeInterval?
    }

    /// The request in [arguments] (a process's launch arguments), or nil when there is none or it
    /// names something else than the refresh and the backup.
    static func request(from arguments: [String]) -> Request? {
      func value(_ name: String) -> String? {
        guard let at = arguments.firstIndex(of: name), at + 1 < arguments.count else { return nil }
        return arguments[at + 1]
      }
      let identifier: String
      switch value("-stubeDebugTask") {
      case "backup": identifier = BackgroundTaskIdentifiers.backup
      case "refresh": identifier = BackgroundTaskIdentifiers.refresh
      default: return nil
      }
      let delay = value("-stubeDebugTaskDelay").flatMap(TimeInterval.init) ?? 0
      let expire = value("-stubeDebugTaskExpire").flatMap(TimeInterval.init)
      guard delay >= 0, (expire ?? 0) >= 0 else { return nil }
      return Request(identifier: identifier, delay: delay, expireAfter: expire)
    }

    /// Starts the request in the process's own launch arguments, if there is one.
    static func startIfRequested(
      _ center: BackgroundTaskCenter, arguments: [String] = ProcessInfo.processInfo.arguments
    ) {
      guard let request = request(from: arguments) else { return }
      BackgroundLog.line("debug task \(request.identifier) in \(request.delay)s")
      DispatchQueue.main.asyncAfter(deadline: .now() + request.delay) {
        let task = DebugBackgroundTask(identifier: request.identifier)
        center.handle(task)
        guard let after = request.expireAfter else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + after) {
          BackgroundLog.line("debug expiry of \(request.identifier)")
          task.expirationHandler?()
        }
      }
    }
  }

  /// The fake task: it only says how it ended.
  final class DebugBackgroundTask: BackgroundTaskHandle {
    let identifier: String
    var expirationHandler: (() -> Void)?
    init(identifier: String) { self.identifier = identifier }
    func setTaskCompleted(success: Bool) {
      BackgroundLog.line("system told \(identifier) completed success=\(success)")
    }
  }
#endif

/// What Dart is told about Background App Refresh when the system refused the schedule.
enum BackgroundRefreshReport {
  /// "denied" or "restricted" only where that setting is the known cause. Low Power Mode pauses
  /// background refresh whatever the setting says, so nothing is named while it is on.
  static func word(_ status: UIBackgroundRefreshStatus, lowPower: Bool) -> String {
    if lowPower { return "unknown" }
    switch status {
    case .denied: return "denied"
    case .restricted: return "restricted"
    default: return "unknown"
    }
  }
}

/// The channel Dart reaches the center through, on any engine. Only the engine that [serves] tasks may
/// say `ready`: the window's Dart schedules and cancels, and the headless engine runs what the system
/// starts, so a window can never take the tasks away from it. The returned channel is the owner of
/// the sink the engine sets.
enum BackgroundTasksChannel {
  static let name = "dev.stube.photos/background_tasks"

  @discardableResult
  static func register(
    messenger: FlutterBinaryMessenger, serves: Bool, center: BackgroundTaskCenter = .shared
  ) -> FlutterMethodChannel {
    let channel = FlutterMethodChannel(name: name, binaryMessenger: messenger)
    channel.setMethodCallHandler { [weak channel] call, result in
      let arguments = call.arguments as? [String: Any]
      switch call.method {
      case "ready":
        guard serves, let channel else {
          result(FlutterError(code: "not_served", message: "this engine does not run tasks", details: nil))
          return
        }
        center.dartIsReady(owner: channel, via: { method, arguments in
          channel.invokeMethod(method, arguments: arguments)
        })
        result(nil)
      case "finished":
        // Answer first: the engine that asked may be let go as a result.
        result(nil)
        center.finished(
          identifier: arguments?["identifier"] as? String ?? "",
          launch: arguments?["launch"] as? Int ?? -1,
          success: arguments?["success"] as? Bool ?? false)
      case "schedule":
        let power = arguments?["requiresExternalPower"] as? Bool ?? false
        if center.schedule(requiresExternalPower: power) {
          result(nil)
        } else {
          result(FlutterError(code: "schedule_refused", message: nil, details: nil))
        }
      case "cancel":
        center.cancelScheduled()
        result(nil)
      case "refreshStatus":
        result(BackgroundRefreshReport.word(
          UIApplication.shared.backgroundRefreshStatus,
          lowPower: ProcessInfo.processInfo.isLowPowerModeEnabled))
      case "yield":
        result(center.yieldRuns())
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    return channel
  }
}

/// A Flutter engine without a screen, for a task that the system starts while no window exists. It runs
/// Dart's `backgroundBackupMain` and is let go once no task is left.
final class BackgroundEngineHost {
  private var engine: FlutterEngine?
  private var channel: FlutterMethodChannel?

  /// Starts the engine if there is none. [register] puts the app's plugins on it. False when Dart could
  /// not start: the tasks waiting for it must then be handed back.
  @discardableResult
  func start(register: (FlutterEngine) -> Void) -> Bool {
    guard engine == nil else { return true }
    let made = FlutterEngine(
      name: "dev.stube.photos.background", project: nil, allowHeadlessExecution: true)
    guard
      made.run(
        withEntrypoint: "backgroundBackupMain", libraryURI: "package:photos/main.dart")
    else { return false }
    register(made)
    channel = BackgroundTasksChannel.register(messenger: made.binaryMessenger, serves: true)
    engine = made
    return true
  }

  func stop() {
    if let channel { BackgroundTaskCenter.shared.dartIsGone(owner: channel) }
    channel = nil
    engine?.destroyContext()
    engine = nil
  }
}
