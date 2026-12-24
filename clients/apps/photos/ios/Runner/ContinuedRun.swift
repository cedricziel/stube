import BackgroundTasks
import Flutter
import Foundation
import UIKit

/// What the run needs of a `BGContinuedProcessingTask`, so a test can bring its own.
protocol ContinuedTaskHandle: AnyObject {
  var expirationHandler: (() -> Void)? { get set }
  var progress: Progress { get }
  func updateTitle(_ title: String, subtitle: String)
  func setTaskCompleted(success: Bool)
}

@available(iOS 26.0, *)
extension BGContinuedProcessingTask: ContinuedTaskHandle {}

/// What the run needs of `BGTaskScheduler` for its one kind of request.
protocol ContinuedTaskScheduling {
  /// Asks for a task that starts now or fails at once: never queued, so a person who is told
  /// nothing happens never finds a backup starting later.
  func submit(identifier: String, title: String, subtitle: String) throws
  func cancel(identifier: String)
}

/// The system's own scheduler. The class itself is iOS 26 and later; below that nothing is submitted.
struct SystemContinuedScheduler: ContinuedTaskScheduling {
  struct Unavailable: Error {}

  func submit(identifier: String, title: String, subtitle: String) throws {
    guard #available(iOS 26.0, *) else { throw Unavailable() }
    let request = BGContinuedProcessingTaskRequest(
      identifier: identifier, title: title, subtitle: subtitle)
    request.strategy = .fail
    try BGTaskScheduler.shared.submit(request)
  }

  func cancel(identifier: String) {
    BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
  }
}

/// The person's backup run as a `BGContinuedProcessingTask` (mobile-apps D8, task 16.2): "Back up now"
/// and the first backup go on when the person leaves Photos, and the system shows how far they are. Dart
/// reaches it through the run keeper's channel (`hold`, `show`, `release`), as it reaches the Android
/// foreground service; a hold the system refuses (iOS before 26, no room, the system under load) is
/// answered `false` and leaving the app then ends the run, as it always did.
///
/// The task is the person's own run, not one of the system's scheduled runs: it never goes through
/// `BackgroundTaskCenter` and a press on "Back up now" does not ask it to yield. All state is on the
/// main thread.
final class ContinuedRun {
  static let shared = ContinuedRun()

  /// The identifier of a submitted task: `<bundle id>.continued.<uuid>`, covered by the wildcard in the
  /// Info.plist.
  static let identifierPrefix = "dev.stube.photos.continued."
  /// What the system is told to let the app register.
  static let wildcard = identifierPrefix + "*"

  static let title = "Backing up photos"
  static let startingSubtitle = "Starting"

  private let scheduler: ContinuedTaskScheduling
  private let isActive: () -> Bool
  private let onMain: (@escaping () -> Void) -> Void
  private let makeIdentifier: () -> String

  private var identifier: String?
  private var task: ContinuedTaskHandle?
  private var shown: (done: Int, total: Int?)?

  /// Called when the system takes the task back while the app is away: the run is cut off.
  var onLost: (() -> Void)?

  init(
    scheduler: ContinuedTaskScheduling = SystemContinuedScheduler(),
    isActive: @escaping () -> Bool = { UIApplication.shared.applicationState == .active },
    onMain: @escaping (@escaping () -> Void) -> Void = { work in
      if Thread.isMainThread { work() } else { DispatchQueue.main.async(execute: work) }
    },
    makeIdentifier: @escaping () -> String = { ContinuedRun.identifierPrefix + UUID().uuidString }
  ) {
    self.scheduler = scheduler
    self.isActive = isActive
    self.onMain = onMain
    self.makeIdentifier = makeIdentifier
  }

  /// Registers the handler for the tasks the system starts. Required before the app finishes launching;
  /// nothing happens below iOS 26.
  func registerHandler() {
    guard #available(iOS 26.0, *) else { return }
    _ = BGTaskScheduler.shared.register(forTaskWithIdentifier: Self.wildcard, using: .main) {
      [weak self] task in
      guard let task = task as? BGContinuedProcessingTask else { return }
      self?.started(task, identifier: task.identifier)
    }
  }

  /// Asks the system to keep the run going. True once it has agreed to start the task; false when it
  /// will not. A second call while one is held says true and asks for nothing.
  func hold() -> Bool {
    if identifier != nil { return true }
    let id = makeIdentifier()
    do {
      try scheduler.submit(identifier: id, title: Self.title, subtitle: Self.startingSubtitle)
    } catch {
      BackgroundLog.line("continued: refused")
      return false
    }
    BackgroundLog.line("continued: asked")
    identifier = id
    return true
  }

  /// The system started [task]. One that is not the one asked for (an older request, or none is held
  /// any more) is handed back at once.
  func started(_ task: ContinuedTaskHandle, identifier startedIdentifier: String? = nil) {
    guard let held = identifier, startedIdentifier == nil || startedIdentifier == held else {
      task.setTaskCompleted(success: true)
      return
    }
    BackgroundLog.line("continued: started")
    self.task = task
    task.expirationHandler = { [weak self, weak task] in
      guard let self, let task else { return }
      self.onMain { self.expired(task) }
    }
    task.updateTitle(Self.title, subtitle: Self.startingSubtitle)
    if let shown { apply(shown.done, shown.total, to: task) }
  }

  /// How far the run is. [total] is nil while it is not known.
  func show(done: Int, total: Int?) {
    shown = (done, total)
    guard let task else { return }
    apply(done, total, to: task)
  }

  /// The run is over: the task ends as done, or the request is taken back if it never started.
  func release() {
    guard let held = identifier else { return }
    BackgroundLog.line("continued: released")
    identifier = nil
    shown = nil
    if let task {
      self.task = nil
      task.setTaskCompleted(success: true)
    } else {
      scheduler.cancel(identifier: held)
    }
  }

  private func apply(_ done: Int, _ total: Int?, to task: ContinuedTaskHandle) {
    if let total, total > 0 {
      task.progress.totalUnitCount = Int64(total)
      task.progress.completedUnitCount = Int64(min(done, total))
      task.updateTitle(Self.title, subtitle: "\(min(done, total)) of \(total)")
    } else {
      // The system must hear that something moves; without a total there is no honest fraction.
      task.progress.totalUnitCount = Int64(done) + 1
      task.progress.completedUnitCount = Int64(done)
      task.updateTitle(Self.title, subtitle: done == 0 ? Self.startingSubtitle : "\(done) so far")
    }
  }

  private func expired(_ expired: ContinuedTaskHandle) {
    guard let task, task === expired else { return }
    BackgroundLog.line("continued: expired")
    self.task = nil
    identifier = nil
    shown = nil
    task.setTaskCompleted(success: false)
    // A run in front of the person is not cut off by the system's progress card going away; one that is
    // out of sight is, and Dart says so.
    if !isActive() { onLost?() }
  }
}

/// `dev.stube.photos/run`, the channel Dart's run keeper speaks on both platforms.
enum ContinuedRunChannel {
  static let name = "dev.stube.photos/run"

  @discardableResult
  static func register(
    messenger: FlutterBinaryMessenger, run: ContinuedRun = .shared
  ) -> FlutterMethodChannel {
    let channel = FlutterMethodChannel(name: name, binaryMessenger: messenger)
    run.onLost = { [weak channel] in channel?.invokeMethod("lost", arguments: nil) }
    channel.setMethodCallHandler { call, result in
      let arguments = call.arguments as? [String: Any]
      switch call.method {
      case "hold":
        result(run.hold())
      case "show":
        run.show(done: arguments?["done"] as? Int ?? 0, total: arguments?["total"] as? Int)
        result(nil)
      case "release":
        run.release()
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    return channel
  }
}
