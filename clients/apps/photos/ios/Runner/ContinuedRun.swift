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

  /// The language the person chose for the account, told by Dart; nil for the phone's.
  static var chosenLanguage: String?

  /// Whether to speak German: what was [chosen], else the first of [preferred] that Stube has.
  static func speaksGerman(chosen: String?, preferred: [String]) -> Bool {
    if let chosen { return chosen.hasPrefix("de") }
    let known = preferred.first { $0.hasPrefix("de") || $0.hasPrefix("en") }
    return known?.hasPrefix("de") ?? false
  }

  private static var german: Bool {
    speaksGerman(chosen: chosenLanguage, preferred: Locale.preferredLanguages)
  }

  static var title: String { german ? "Fotos werden gesichert" : "Backing up photos" }
  static var startingSubtitle: String { german ? "Startet" : "Starting" }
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
    var words: String
    var bar: Int?
  }

  /// What a full bar counts. It never changes, so the bar does not jump when more becomes known.
  static let barSteps: Int64 = 1_000_000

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
    // What a run the system did not hold said is not this one's.
    shown = nil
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
    apply(shown ?? Shown(words: Self.startingSubtitle, bar: nil), to: task)
    answerWaiting(true)
  }

  /// How far the run is, in the words Dart made: how many items are left, or what the run waits for.
  /// [bar] is of [barSteps] and nil while it is not known. It moves inside an item too, so the system
  /// sees progress while one large item goes. What is said before the system started the task is kept.
  func show(words: String, bar: Int?) {
    let now = Shown(words: words, bar: bar)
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
    task.progress.totalUnitCount = Self.barSteps
    if let bar = shown.bar {
      task.progress.completedUnitCount = min(max(Int64(bar), 0), Self.barSteps)
    }
    task.updateTitle(Self.title, subtitle: shown.words)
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
  /// Where Dart tells the language chosen for the account.
  static let languageName = "dev.stube.photos/notice_language"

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
          words: arguments?["words"] as? String ?? ContinuedRun.startingSubtitle,
          bar: arguments?["bar"] as? Int)
        result(nil)
      case "release":
        run.release()
        result(nil)
      default:
        result(FlutterMethodNotImplemented)
      }
    }
    FlutterMethodChannel(name: languageName, binaryMessenger: messenger)
      .setMethodCallHandler { call, result in
        guard call.method == "choose" else { return result(FlutterMethodNotImplemented) }
        ContinuedRun.chosenLanguage = call.arguments as? String
        result(nil)
      }
    return channel
  }
}
