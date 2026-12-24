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
  /// Registers the handler of the one task [identifier] will start. False when the system does not
  /// know the identifier (not covered by the Info.plist) or is below iOS 26; then nothing is submitted.
  func register(identifier: String, handler: @escaping (ContinuedTaskHandle) -> Void) -> Bool
  /// Asks for a task that starts now or fails at once: never queued, so a person who is told
  /// nothing happens never finds a backup starting later.
  func submit(identifier: String, title: String, subtitle: String) throws
  func cancel(identifier: String)
}

/// The system's own scheduler. The class itself is iOS 26 and later; below that nothing is submitted.
struct SystemContinuedScheduler: ContinuedTaskScheduling {
  struct Unavailable: Error {}

  func register(identifier: String, handler: @escaping (ContinuedTaskHandle) -> Void) -> Bool {
    guard #available(iOS 26.0, *) else { return false }
    return BGTaskScheduler.shared.register(forTaskWithIdentifier: identifier, using: .main) { task in
      guard let task = task as? BGContinuedProcessingTask else {
        task.setTaskCompleted(success: true)
        return
      }
      handler(task)
    }
  }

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
/// foreground service. A hold is answered only once the system has started the task, and `false` when it
/// refuses (iOS before 26, no room, the system under load) or does not start it in time; leaving the app
/// then ends the run, as it always did.
///
/// The task is the person's own run, not one of the system's scheduled runs: it never goes through
/// `BackgroundTaskCenter` and a press on "Back up now" does not ask it to yield. All state is on the
/// main thread.
final class ContinuedRun {
  static let shared = ContinuedRun()

  /// The identifier of a submitted task: `<bundle id>.continued.<uuid>`, covered by the wildcard in the
  /// Info.plist. Each is registered once, right before its submit, and never again.
  static let identifierPrefix = "dev.stube.photos.continued."
  /// What the Info.plist permits.
  static let wildcard = identifierPrefix + "*"

  static let title = "Backing up photos"
  static let startingSubtitle = "Starting"
  /// How long the system has to start a task it accepted before the request is taken back.
  static let startTimeout: TimeInterval = 10

  private let scheduler: ContinuedTaskScheduling
  private let onMain: (@escaping () -> Void) -> Void
  private let makeIdentifier: () -> String
  private let after: (TimeInterval, @escaping () -> Void) -> Void

  private var identifier: String?
  private var task: ContinuedTaskHandle?
  private var shown: Shown?
  /// Who waits to hear whether the system started the task.
  private var waiting: [(Bool) -> Void] = []

  private struct Shown {
    var done: Int
    var total: Int?
    var bytes: Int
    var bytesTotal: Int?
  }

  /// Called whenever the system takes the task back, in front of the person or not: Dart ends the run
  /// only when the app is out of sight, and says that leaving it ends the run from then on.
  var onLost: (() -> Void)?

  init(
    scheduler: ContinuedTaskScheduling = SystemContinuedScheduler(),
    onMain: @escaping (@escaping () -> Void) -> Void = { work in
      if Thread.isMainThread { work() } else { DispatchQueue.main.async(execute: work) }
    },
    makeIdentifier: @escaping () -> String = { ContinuedRun.identifierPrefix + UUID().uuidString },
    after: @escaping (TimeInterval, @escaping () -> Void) -> Void = { seconds, work in
      DispatchQueue.main.asyncAfter(deadline: .now() + seconds, execute: work)
    }
  ) {
    self.scheduler = scheduler
    self.onMain = onMain
    self.makeIdentifier = makeIdentifier
    self.after = after
  }

  /// Asks the system to keep the run going and tells [answer] once it knows: true when the system has
  /// started the task, false when it refused, never started it within [startTimeout], or the run ended
  /// first. A request that is already under way gets the same answer. Nothing is submitted when the
  /// identifier cannot be registered.
  func hold(_ answer: @escaping (Bool) -> Void) {
    if identifier != nil {
      if task != nil { answer(true) } else { waiting.append(answer) }
      return
    }
    let id = makeIdentifier()
    let registered = scheduler.register(identifier: id) { [weak self] task in
      self?.onMain { self?.started(task, identifier: id) }
    }
    guard registered else {
      BackgroundLog.line("continued: not registered")
      answer(false)
      return
    }
    do {
      try scheduler.submit(identifier: id, title: Self.title, subtitle: Self.startingSubtitle)
    } catch {
      BackgroundLog.line("continued: refused")
      answer(false)
      return
    }
    BackgroundLog.line("continued: asked")
    identifier = id
    waiting.append(answer)
    after(Self.startTimeout) { [weak self] in self?.onMain { self?.notStarted(id) } }
  }

  /// The system started [task]. One that is not the one asked for (an older request, or none is held
  /// any more) is handed back at once.
  func started(_ task: ContinuedTaskHandle, identifier startedIdentifier: String) {
    guard let held = identifier, startedIdentifier == held, self.task == nil else {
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
    if let shown { apply(shown, to: task) }
    answerWaiting(true)
  }

  /// How far the run is. [total] is nil while it is not known. [bytes] of [bytesTotal] moves inside an
  /// item too, so the system sees progress while one large item goes.
  func show(done: Int, total: Int?, bytes: Int = 0, bytesTotal: Int? = nil) {
    let now = Shown(done: done, total: total, bytes: bytes, bytesTotal: bytesTotal)
    shown = now
    guard let task else { return }
    apply(now, to: task)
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
    answerWaiting(false)
  }

  private func notStarted(_ asked: String) {
    guard identifier == asked, task == nil else { return }
    BackgroundLog.line("continued: never started")
    identifier = nil
    shown = nil
    scheduler.cancel(identifier: asked)
    answerWaiting(false)
  }

  private func answerWaiting(_ started: Bool) {
    let answers = waiting
    waiting = []
    for answer in answers { answer(started) }
  }

  private func apply(_ shown: Shown, to task: ContinuedTaskHandle) {
    let done = shown.done
    let words: String
    if let total = shown.total, total > 0 {
      words = "\(min(done, total)) of \(total)"
    } else {
      words = done == 0 ? Self.startingSubtitle : "\(done) so far"
    }
    if let bytesTotal = shown.bytesTotal, bytesTotal > 0 {
      // Inside an item the bytes move, so one large video is not a task that appears stalled.
      task.progress.totalUnitCount = Int64(bytesTotal)
      task.progress.completedUnitCount = Int64(min(max(shown.bytes, 0), bytesTotal))
    } else if let total = shown.total, total > 0 {
      task.progress.totalUnitCount = Int64(total)
      task.progress.completedUnitCount = Int64(min(done, total))
    } else {
      // The system must hear that something moves; without a total there is no honest fraction.
      task.progress.totalUnitCount = Int64(done) + 1
      task.progress.completedUnitCount = Int64(done)
    }
    task.updateTitle(Self.title, subtitle: words)
  }

  private func expired(_ expired: ContinuedTaskHandle) {
    guard let task, task === expired else { return }
    BackgroundLog.line("continued: expired")
    self.task = nil
    identifier = nil
    shown = nil
    task.setTaskCompleted(success: false)
    // Always told: Dart ends the run when the app is out of sight, and else goes on but stops promising
    // that leaving the app lets it go on.
    onLost?()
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
        run.hold { result($0) }
      case "show":
        run.show(
          done: arguments?["done"] as? Int ?? 0, total: arguments?["total"] as? Int,
          bytes: arguments?["bytes"] as? Int ?? 0, bytesTotal: arguments?["bytesTotal"] as? Int)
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
