import BackgroundTasks
import Flutter
import Foundation
import Testing
import UIKit

@testable import Runner

private final class FakeTask: BackgroundTaskHandle {
  let identifier: String
  var expirationHandler: (() -> Void)?
  private(set) var completions: [Bool] = []
  init(_ identifier: String) { self.identifier = identifier }
  func setTaskCompleted(success: Bool) { completions.append(success) }
}

private final class FakeScheduler: BackgroundTaskScheduling {
  private(set) var submitted: [BGTaskRequest] = []
  private(set) var cancelled: [String] = []
  var failure: Error?
  var refused = Set<String>()
  func submit(_ request: BGTaskRequest) throws {
    if refused.contains(request.identifier) { throw NSError(domain: "test", code: 1) }
    if let failure { throw failure }
    submitted.append(request)
  }
  func cancel(identifier: String) { cancelled.append(identifier) }
}

private final class Calls {
  var sent: [(String, [String: Any])] = []
  let owner = NSObject()
  var engines = 0
  var idle = 0
  private var deferred: [(delay: TimeInterval, work: () -> Void)] = []

  func put(off delay: TimeInterval, _ work: @escaping () -> Void) { deferred.append((delay, work)) }

  /// Runs what was put off to the next turn of the main queue (no delay) or past the grace (the rest).
  func runNextTurn() { run { $0 == 0 } }
  func runAfterGrace() { run { $0 > 0 } }

  private func run(_ which: (TimeInterval) -> Bool) {
    let due = deferred.filter { which($0.delay) }
    deferred = deferred.filter { !which($0.delay) }
    due.forEach { $0.work() }
  }

  func launches() -> [Int] {
    sent.filter { $0.0 == "launch" }.compactMap { $0.1["launch"] as? Int }
  }
}

struct BackgroundTasksTests {
  private func center(
    _ scheduler: FakeScheduler = FakeScheduler(), calls: Calls = Calls(), now: Date = Date(timeIntervalSince1970: 1000)
  ) -> (BackgroundTaskCenter, Calls) {
    let center = BackgroundTaskCenter(
      scheduler: scheduler, graceSeconds: 5, now: { now },
      after: { delay, work in calls.put(off: delay, work) },
      onMain: { $0() })
    center.needsEngine = { calls.engines += 1 }
    center.onIdle = { calls.idle += 1 }
    return (center, calls)
  }

  private func listen(_ center: BackgroundTaskCenter, _ calls: Calls) {
    center.dartIsReady(owner: calls.owner, via: { method, arguments in calls.sent.append((method, arguments)) })
  }

  // MARK: the Info.plist

  @Test func infoPlistDeclaresOnlyFetchAndProcessing() {
    let info = Bundle.main.infoDictionary ?? [:]
    #expect(Set(info["UIBackgroundModes"] as? [String] ?? []) == ["fetch", "processing"])
    #expect((info["UIBackgroundModes"] as? [String])?.count == 2)
    #expect(
      Set(info["BGTaskSchedulerPermittedIdentifiers"] as? [String] ?? [])
        == [
          "dev.stube.photos.refresh", "dev.stube.photos.backup", "dev.stube.photos.continued.*",
        ])
  }

  // MARK: the requests

  @Test func theRefreshWaitsAnHourAndTheBackupNeedsTheNetwork() {
    let now = Date(timeIntervalSince1970: 5000)
    let refresh = BackgroundTaskPlan.refresh(now: now)
    #expect(refresh.identifier == "dev.stube.photos.refresh")
    #expect(refresh.earliestBeginDate == now.addingTimeInterval(3600))

    let onPower = BackgroundTaskPlan.backup(requiresExternalPower: true)
    #expect(onPower.identifier == "dev.stube.photos.backup")
    #expect(onPower.requiresNetworkConnectivity)
    #expect(onPower.requiresExternalPower)
    #expect(!BackgroundTaskPlan.backup(requiresExternalPower: false).requiresExternalPower)
  }

  @Test func schedulingReplacesTheTwoRequestsAndNeverThrows() {
    let scheduler = FakeScheduler()
    let (center, _) = center(scheduler, now: Date(timeIntervalSince1970: 1000))
    center.schedule(requiresExternalPower: true)
    #expect(scheduler.cancelled == BackgroundTaskIdentifiers.all)
    #expect(scheduler.submitted.map(\.identifier) == BackgroundTaskIdentifiers.all)
    #expect((scheduler.submitted[1] as? BGProcessingTaskRequest)?.requiresExternalPower == true)

    scheduler.failure = NSError(domain: "BGTaskSchedulerErrorDomain", code: 3)  // refresh is off
    center.schedule(requiresExternalPower: false)
    center.cancelScheduled()
    #expect(scheduler.cancelled.count == 6)
  }

  @Test func schedulingFailsOnlyWhenBothRequestsAreRefused() {
    let scheduler = FakeScheduler()
    let (center, _) = center(scheduler)
    let window = FakeMessenger()
    let channel = BackgroundTasksChannel.register(messenger: window, serves: false, center: center)
    withExtendedLifetime(channel) {
      for identifier in BackgroundTaskIdentifiers.all {
        scheduler.refused = [identifier]
        #expect(window.call("schedule") == nil)
      }
      scheduler.refused = Set(BackgroundTaskIdentifiers.all)
      #expect((window.call("schedule") as? FlutterError)?.code == "schedule_refused")
    }
  }

  @Test func backgroundRefreshIsNamedOnlyWhereItIsTheKnownCause() {
    #expect(BackgroundRefreshReport.word(.denied, lowPower: false) == "denied")
    #expect(BackgroundRefreshReport.word(.restricted, lowPower: false) == "restricted")
    #expect(BackgroundRefreshReport.word(.available, lowPower: false) == "unknown")
    #expect(BackgroundRefreshReport.word(.denied, lowPower: true) == "unknown")
  }

  @Test func turningItOffCancelsExactlyOurTwoIdentifiersAndNoOtherTask() {
    let scheduler = FakeScheduler()
    let (center, _) = center(scheduler)
    center.cancelScheduled()
    #expect(
      scheduler.cancelled == ["dev.stube.photos.refresh", "dev.stube.photos.backup"],
      "slice D's own task is never in this list")
  }

  // MARK: a task and Dart

  @Test func aTaskWaitsForDartAndIsDeliveredOnceItIsReady() {
    let (center, calls) = center()
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    #expect(calls.engines == 1, "no Dart side yet: an engine is asked for")
    #expect(calls.sent.isEmpty)

    listen(center, calls)
    #expect(calls.sent.count == 1)
    #expect(calls.sent.first?.0 == "launch")
    #expect(calls.sent.first?.1["identifier"] as? String == "dev.stube.photos.backup")
    #expect(calls.sent.first?.1["launch"] as? Int != nil)

    listen(center, calls)
    #expect(calls.sent.count == 1, "a task is delivered once")
  }

  @Test func aTaskThatComesWhileDartListensIsSentAtOnce() {
    let (center, calls) = center()
    listen(center, calls)
    center.handle(FakeTask("dev.stube.photos.refresh"))
    #expect(calls.engines == 0)
    #expect(calls.sent.map(\.0) == ["launch"])
  }

  @Test func finishedCompletesTheTaskAndTheHostIsToldOnALaterTurn() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    let launch = calls.launches()[0]

    center.finished(identifier: "dev.stube.photos.backup", launch: launch, success: true)
    #expect(task.completions == [true])
    #expect(calls.idle == 0, "not inside the call that finished the task")

    calls.runNextTurn()
    #expect(calls.idle == 1)

    center.finished(identifier: "dev.stube.photos.backup", launch: launch, success: false)
    calls.runNextTurn()
    #expect(task.completions == [true], "a second answer does nothing")
    #expect(calls.idle == 1)
  }

  @Test func theEngineIsKeptWhenAnotherTaskCameInBeforeTheLaterTurn() {
    let (center, calls) = center()
    listen(center, calls)
    center.handle(FakeTask("dev.stube.photos.backup"))
    center.finished(
      identifier: "dev.stube.photos.backup", launch: calls.launches()[0], success: true)
    center.handle(FakeTask("dev.stube.photos.refresh"))

    calls.runNextTurn()
    #expect(calls.idle == 0, "a task is still running")
  }

  @Test func theSystemsExpiryTellsDartAndCompletesTheTaskAsFailedAfterTheGrace() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)

    task.expirationHandler?()
    #expect(calls.sent.map(\.0) == ["launch", "expire"])
    #expect(
      calls.sent[1].1["launch"] as? Int == calls.launches()[0], "the expiry names the run it is for")
    #expect(task.completions.isEmpty, "Dart gets the grace to stop")

    calls.runAfterGrace()
    #expect(task.completions == [false])
    calls.runNextTurn()
    #expect(calls.idle == 0, "Dart has not said it stopped: the engine is kept (see the next tests)")
    center.finished(
      identifier: "dev.stube.photos.backup", launch: calls.launches()[0], success: false)
    calls.runNextTurn()
    #expect(calls.idle == 1)
    #expect(task.completions == [false], "its answer does not complete the task a second time")
  }

  // MARK: the engine outlives a run Dart is still unwinding

  @Test func theEngineIsNotLetGoOfWhileDartUnwindsARunTheSystemTookBack() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    task.expirationHandler?()
    calls.runAfterGrace()  // the grace is over: the task is failed for the system
    calls.runNextTurn()
    #expect(task.completions == [false])
    #expect(calls.idle == 0, "the run still holds the backup lock; destroying the engine would leave it behind")

    center.finished(
      identifier: "dev.stube.photos.backup", launch: calls.launches()[0], success: false)
    #expect(calls.idle == 0, "not inside the call that finished it")
    calls.runNextTurn()
    #expect(calls.idle == 1, "the run released its locks before it answered")
  }

  @Test func aRunThatNeverAnswersDoesNotKeepTheEngineForEver() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    task.expirationHandler?()
    calls.runAfterGrace()
    calls.runNextTurn()
    #expect(calls.idle == 0)

    calls.runAfterGrace()  // the bound on the unwinding
    calls.runNextTurn()
    #expect(calls.idle == 1)
  }

  @Test func theEngineIsAlsoKeptForARunANewerStartOfTheSameSlotReplaced() {
    let (center, calls) = center()
    listen(center, calls)
    let first = FakeTask("dev.stube.photos.backup")
    let second = FakeTask("dev.stube.photos.backup")
    center.handle(first)
    center.handle(second)
    let launches = calls.launches()
    #expect(first.completions == [false])

    center.finished(identifier: "dev.stube.photos.backup", launch: launches[1], success: true)
    calls.runNextTurn()
    #expect(calls.idle == 0, "the replaced run is still unwinding")
    center.finished(identifier: "dev.stube.photos.backup", launch: launches[0], success: false)
    calls.runNextTurn()
    #expect(calls.idle == 1)
    #expect(second.completions == [true] && first.completions == [false])
  }

  @Test func anEngineThatIsGoneTakesItsUnwindingRunsWithIt() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    task.expirationHandler?()
    calls.runAfterGrace()
    center.dartIsGone(owner: calls.owner)
    center.finished(identifier: "dev.stube.photos.backup", launch: calls.launches()[0], success: false)
    calls.runNextTurn()
    calls.runAfterGrace()
    #expect(calls.idle == 1, "nothing is waited for once the Dart side is gone, and the host is told once")
  }

  @Test func aTaskDartFinishedInTimeIsNotFailedByTheGraceAfterwards() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    task.expirationHandler?()
    center.finished(
      identifier: "dev.stube.photos.backup", launch: calls.launches()[0], success: false)

    calls.runAfterGrace()
    #expect(task.completions == [false], "completed once")
  }

  // MARK: the debug launch argument

  #if DEBUG
    @Test func theDebugArgumentNamesTheBackupOrTheRefreshAndNothingElse() {
      let backup = BackgroundTaskDebug.request(from: ["Runner", "-stubeDebugTask", "backup"])
      #expect(backup == .init(identifier: "dev.stube.photos.backup", delay: 0, expireAfter: nil))
      let refresh = BackgroundTaskDebug.request(from: ["-stubeDebugTask", "refresh", "-stubeDebugTaskDelay", "20"])
      #expect(refresh == .init(identifier: "dev.stube.photos.refresh", delay: 20, expireAfter: nil))
      #expect(BackgroundTaskDebug.request(from: ["-stubeDebugTask", "upload-events"]) == nil)
      #expect(BackgroundTaskDebug.request(from: ["-stubeDebugTask"]) == nil)
      #expect(BackgroundTaskDebug.request(from: []) == nil)
      #expect(BackgroundTaskDebug.request(from: ["-stubeDebugTask", "backup", "-stubeDebugTaskDelay", "-5"]) == nil)
    }

    @Test func theDebugArgumentCanExpireTheTaskAfterSomeSeconds() {
      let request = BackgroundTaskDebug.request(
        from: ["-stubeDebugTask", "backup", "-stubeDebugTaskDelay", "10", "-stubeDebugTaskExpire", "30"])
      #expect(request == .init(identifier: "dev.stube.photos.backup", delay: 10, expireAfter: 30))
    }

    @Test func theFakeTaskIsServedLikeASystemsTask() {
      let (center, calls) = center()
      listen(center, calls)
      let task = DebugBackgroundTask(identifier: "dev.stube.photos.backup")
      center.handle(task)
      #expect(calls.sent.first?.0 == "launch")
      task.expirationHandler?()
      #expect(calls.sent.map(\.0) == ["launch", "expire"])
      center.finished(
        identifier: "dev.stube.photos.backup", launch: calls.launches()[0], success: false)
    }
  #endif

  // MARK: a second start of the same identifier

  @Test func aNewTaskOfTheSameIdentifierEndsTheOldRunAndTellsDartToStopIt() {
    let (center, calls) = center()
    listen(center, calls)
    let first = FakeTask("dev.stube.photos.backup")
    let second = FakeTask("dev.stube.photos.backup")
    center.handle(first)
    center.handle(second)

    let launches = calls.launches()
    #expect(launches.count == 2)
    #expect(launches[0] != launches[1])
    #expect(first.completions == [false])
    #expect(
      calls.sent.map(\.0) == ["launch", "expire", "launch"],
      "the older run is expired before the newer one starts")
    #expect(calls.sent[1].1["launch"] as? Int == launches[0])
  }

  @Test func aLateAnswerOfTheOlderRunDoesNotCompleteTheNewTask() {
    let (center, calls) = center()
    listen(center, calls)
    let first = FakeTask("dev.stube.photos.backup")
    let second = FakeTask("dev.stube.photos.backup")
    center.handle(first)
    center.handle(second)
    let launches = calls.launches()

    center.finished(identifier: "dev.stube.photos.backup", launch: launches[0], success: true)
    #expect(second.completions.isEmpty, "that answer belongs to the first run")
    #expect(first.completions == [false])

    center.finished(identifier: "dev.stube.photos.backup", launch: launches[1], success: true)
    #expect(second.completions == [true])
  }

  @Test func aRunThatWasStillWaitingForDartIsDroppedWhenANewerOneReplacesIt() {
    let (center, calls) = center()
    let first = FakeTask("dev.stube.photos.backup")
    let second = FakeTask("dev.stube.photos.backup")
    center.handle(first)
    center.handle(second)
    listen(center, calls)

    #expect(calls.launches().count == 1, "Dart only hears about the newer run")
    #expect(first.completions == [false])
  }

  @Test func theOlderTasksOwnExpiryDoesNothingOnceItWasReplaced() {
    let (center, calls) = center()
    listen(center, calls)
    let first = FakeTask("dev.stube.photos.backup")
    center.handle(first)
    center.handle(FakeTask("dev.stube.photos.backup"))
    let sentBefore = calls.sent.count

    first.expirationHandler?()
    #expect(calls.sent.count == sentBefore)
  }

  @Test func whenDartIsGoneTheNextTaskAsksForAnotherEngine() {
    let (center, calls) = center()
    listen(center, calls)
    center.dartIsGone(owner: calls.owner)
    center.handle(FakeTask("dev.stube.photos.refresh"))
    #expect(calls.engines == 1)
    #expect(calls.sent.isEmpty)
  }

  @Test func whenNoEngineCanStartTheWaitingTasksAreHandedBackAsFailed() {
    let (center, calls) = center()
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    center.engineFailed()

    #expect(task.completions == [false])
    calls.runNextTurn()
    #expect(calls.idle == 1)
    listen(center, calls)
    #expect(calls.sent.isEmpty, "a task that was given up is not delivered later")
  }

  // MARK: threads

  @Test func theSystemsExpiryHandlerIsMovedToTheMainThreadBeforeItTouchesTheCenter() async {
    let center = BackgroundTaskCenter(scheduler: FakeScheduler(), graceSeconds: 600)
    let task = FakeTask("dev.stube.photos.backup")
    let owner = NSObject()
    let onMainThread = await withCheckedContinuation { (continuation: CheckedContinuation<Bool, Never>) in
      center.dartIsReady(owner: owner, via: { method, _ in
        if method == "expire" { continuation.resume(returning: Thread.isMainThread) }
      })
      center.handle(task)
      DispatchQueue.global().async { task.expirationHandler?() }
    }
    #expect(onMainThread)
  }

  // MARK: the window and the headless engine

  @Test func anEngineThatIsNotTheListeningOneCannotClearTheSink() {
    let (center, calls) = center()
    listen(center, calls)
    center.dartIsGone(owner: NSObject())  // another engine (the window's) went away
    center.handle(FakeTask("dev.stube.photos.backup"))
    #expect(calls.sent.map(\.0) == ["launch"], "the listener still gets tasks")
    #expect(calls.engines == 0)
  }

  @Test func theWindowsChannelRefusesReadyAndTheHeadlessOneAccepts() {
    let (center, calls) = center()
    let window = FakeMessenger()
    let headless = FakeMessenger()
    // The host keeps the channel it registers (it is the sink's owner); so does the test.
    let windowChannel = BackgroundTasksChannel.register(messenger: window, serves: false, center: center)
    let headlessChannel = BackgroundTasksChannel.register(messenger: headless, serves: true, center: center)
    withExtendedLifetime((windowChannel, headlessChannel)) {

    #expect(window.call("ready") is FlutterError, "the window never takes the tasks")
    center.handle(FakeTask("dev.stube.photos.backup"))
    #expect(calls.engines == 1, "with only the window around, a task still asks for an engine")

    #expect(headless.call("ready") == nil)
    #expect(window.call("schedule", ["requiresExternalPower": false]) == nil, "the window schedules")
    }
  }

  // MARK: a wake of the upload session

  @Test func aWakeOfTheUploadSessionIsServedLikeATaskAndTheSystemsHandlerIsCalledOnce() {
    let (center, calls) = center()
    listen(center, calls)
    var completed = 0
    let wake = UploadEventsWake(session: "dev.stube.photos.upload.wifi") { _ in completed += 1 }
    center.handle(wake)

    #expect(calls.sent.first?.1["identifier"] as? String == "dev.stube.photos.upload-events")
    #expect(calls.sent.first?.1["session"] as? String == "dev.stube.photos.upload.wifi")
    center.finished(
      identifier: "dev.stube.photos.upload-events", launch: calls.launches()[0], success: true)
    center.finished(
      identifier: "dev.stube.photos.upload-events", launch: calls.launches()[0], success: true)
    #expect(completed == 1)
  }

  @Test func aWakeThatDartDoesNotAnswerIsStoppedAtItsDeadlineAndThenGivenBack() {
    let (center, calls) = center()
    listen(center, calls)
    var completed = 0
    center.handle(UploadEventsWake(session: "dev.stube.photos.upload.wifi") { _ in completed += 1 })

    calls.runAfterGrace()  // the deadline: Dart is told to stop
    #expect(calls.sent.map(\.0) == ["launch", "expire"])
    #expect(completed == 0)
    calls.runAfterGrace()  // the grace after it
    #expect(completed == 1, "iOS's handler is called before the system loses patience")
  }

  // MARK: "Back up now" during a scheduled run

  @Test func yieldingTellsEveryRunThatIsGoingToStopWithoutFailingItsTask() {
    let (center, calls) = center()
    listen(center, calls)
    let backup = FakeTask("dev.stube.photos.backup")
    let refresh = FakeTask("dev.stube.photos.refresh")
    let wake = UploadEventsWake(session: "dev.stube.photos.upload.wifi") { _ in }
    center.handle(backup)
    center.handle(refresh)
    center.handle(wake)

    #expect(center.yieldRuns())
    let expired = calls.sent.filter { $0.0 == "expire" }
    #expect(expired.count == 3, "a refresh and a wake may hold the run lock too")
    #expect(expired.allSatisfy { $0.1["reason"] as? String == "yield" })
    #expect(Set(expired.compactMap { $0.1["identifier"] as? String }).count == 3)
    calls.runAfterGrace()
    #expect(backup.completions.isEmpty && refresh.completions.isEmpty, "Dart finishes them itself")
  }

  @Test func yieldingHandsBackATaskThatStillWaitsForAnEngineAsDone() {
    let (center, calls) = center()
    let waiting = FakeTask("dev.stube.photos.backup")
    center.handle(waiting)  // no Dart yet

    #expect(center.yieldRuns())
    #expect(waiting.completions == [true], "nothing done, nothing wrong")
    calls.runNextTurn()
    #expect(calls.idle == 1)
    listen(center, calls)
    #expect(calls.sent.isEmpty, "it does not start in the middle of the person's run")
  }

  @Test func yieldingWithNothingGoingOnAnswersFalse() {
    let (center, calls) = center()
    listen(center, calls)
    #expect(!center.yieldRuns())
    #expect(calls.sent.isEmpty)
  }

  // MARK: two sessions at once

  @Test func wakesOfTwoSessionsGoOnSideBySideAndOnlyTheSameSessionReplaces() {
    let (center, calls) = center()
    listen(center, calls)
    var done: [String] = []
    let wifi = UploadEventsWake(session: "dev.stube.photos.upload.wifi") { _ in done.append("wifi") }
    let both = UploadEventsWake(session: "dev.stube.photos.upload.any") { _ in done.append("any") }
    center.handle(wifi)
    center.handle(both)
    #expect(calls.sent.map(\.0) == ["launch", "launch"], "the second wake does not expire the first")

    center.finished(
      identifier: "dev.stube.photos.upload-events", launch: calls.launches()[0], success: true)
    #expect(done == ["wifi"])
    center.finished(
      identifier: "dev.stube.photos.upload-events", launch: calls.launches()[1], success: true)
    #expect(done == ["wifi", "any"])

    let again = UploadEventsWake(session: "dev.stube.photos.upload.wifi") { _ in done.append("again") }
    let newer = UploadEventsWake(session: "dev.stube.photos.upload.wifi") { _ in done.append("newer") }
    center.handle(again)
    center.handle(newer)
    #expect(done.contains("again"), "the same session's older wake is over")
  }

  // MARK: channels on both engines

  @Test func theChannelsABackupRunNeedsAreRegisteredByOneFunction() {
    let messenger = FakeMessenger()
    AppChannels.registerForBackup(messenger: messenger)
    #expect(Set(AppChannels.backupChannelNames).isSubset(of: Set(messenger.handlers.keys)))
  }
}

final class FakeMessenger: NSObject, FlutterBinaryMessenger {
  var handlers: [String: FlutterBinaryMessageHandler] = [:]
  /// Whether the last answer of [callLater] was given on the main thread.
  private(set) var lastReplyWasOnMain = false

  func send(onChannel channel: String, message: Data?) {}
  func send(onChannel channel: String, message: Data?, binaryReply callback: FlutterBinaryReply? = nil) {}
  func setMessageHandlerOnChannel(
    _ channel: String, binaryMessageHandler handler: FlutterBinaryMessageHandler? = nil
  ) -> FlutterBinaryMessengerConnection {
    handlers[channel] = handler
    return FlutterBinaryMessengerConnection(handlers.count)
  }
  func cleanUpConnection(_ connection: FlutterBinaryMessengerConnection) {}

  /// What Dart's `invokeMethod` gets back: the value, or a `FlutterError`.
  func call(_ method: String, _ arguments: Any? = nil, on channel: String = BackgroundTasksChannel.name)
    -> Any?
  {
    let codec = FlutterStandardMethodCodec.sharedInstance()
    let message = codec.encode(FlutterMethodCall(methodName: method, arguments: arguments))
    var answer: Any?
    handlers[channel]?(message) { data in
      answer = data.flatMap { codec.decodeEnvelope($0) }
    }
    return answer is NSNull ? nil : answer
  }

  /// The same for a handler that answers later (it does its work on a `Task`).
  func callLater(_ method: String, _ arguments: Any? = nil, on channel: String) async -> Any? {
    let codec = FlutterStandardMethodCodec.sharedInstance()
    let message = codec.encode(FlutterMethodCall(methodName: method, arguments: arguments))
    return await withCheckedContinuation { (continuation: CheckedContinuation<Any?, Never>) in
      handlers[channel]?(message) { data in
        self.lastReplyWasOnMain = Thread.isMainThread
        let answer = data.flatMap { codec.decodeEnvelope($0) }
        continuation.resume(returning: answer is NSNull ? nil : answer)
      }
    }
  }
}
