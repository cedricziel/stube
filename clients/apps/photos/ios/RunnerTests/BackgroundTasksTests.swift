import BackgroundTasks
import Foundation
import Testing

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
  private(set) var cancelled = 0
  var failure: Error?
  func submit(_ request: BGTaskRequest) throws {
    if let failure { throw failure }
    submitted.append(request)
  }
  func cancelAll() { cancelled += 1 }
}

private final class Calls {
  var sent: [(String, [String: Any])] = []
  var engines = 0
  var idle = 0
  var deferred: [() -> Void] = []
}

struct BackgroundTasksTests {
  private func center(
    _ scheduler: FakeScheduler = FakeScheduler(), calls: Calls = Calls(), now: Date = Date(timeIntervalSince1970: 1000)
  ) -> (BackgroundTaskCenter, Calls) {
    let center = BackgroundTaskCenter(
      scheduler: scheduler, graceSeconds: 5, now: { now },
      after: { _, work in calls.deferred.append(work) })
    center.needsEngine = { calls.engines += 1 }
    center.onIdle = { calls.idle += 1 }
    return (center, calls)
  }

  private func listen(_ center: BackgroundTaskCenter, _ calls: Calls) {
    center.sink = { method, arguments in calls.sent.append((method, arguments)) }
    center.dartIsReady()
  }

  // MARK: the Info.plist

  @Test func infoPlistDeclaresOnlyFetchAndProcessing() {
    let info = Bundle.main.infoDictionary ?? [:]
    #expect(Set(info["UIBackgroundModes"] as? [String] ?? []) == ["fetch", "processing"])
    #expect((info["UIBackgroundModes"] as? [String])?.count == 2)
    #expect(
      Set(info["BGTaskSchedulerPermittedIdentifiers"] as? [String] ?? [])
        == ["dev.stube.photos.refresh", "dev.stube.photos.backup"])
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

  @Test func schedulingReplacesWhatWasAskedBeforeAndNeverThrows() {
    let scheduler = FakeScheduler()
    let (center, _) = center(scheduler, now: Date(timeIntervalSince1970: 1000))
    center.schedule(requiresExternalPower: true)
    #expect(scheduler.cancelled == 1)
    #expect(scheduler.submitted.map(\.identifier) == BackgroundTaskIdentifiers.all)
    #expect((scheduler.submitted[1] as? BGProcessingTaskRequest)?.requiresExternalPower == true)

    scheduler.failure = NSError(domain: "BGTaskSchedulerErrorDomain", code: 3)  // refresh is off
    center.schedule(requiresExternalPower: false)
    center.cancelScheduled()
    #expect(scheduler.cancelled == 3)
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

    center.dartIsReady()
    #expect(calls.sent.count == 1, "a task is delivered once")
  }

  @Test func aTaskThatComesWhileDartListensIsSentAtOnce() {
    let (center, calls) = center()
    listen(center, calls)
    center.handle(FakeTask("dev.stube.photos.refresh"))
    #expect(calls.engines == 0)
    #expect(calls.sent.map(\.0) == ["launch"])
  }

  @Test func finishedCompletesTheTaskWithDartsAnswerAndThenTheHostIsIdle() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)

    center.finished(identifier: "dev.stube.photos.backup", success: true)
    #expect(task.completions == [true])
    #expect(calls.idle == 1)

    center.finished(identifier: "dev.stube.photos.backup", success: false)
    #expect(task.completions == [true], "a second answer does nothing")
    #expect(calls.idle == 1)
  }

  @Test func theSystemsExpiryTellsDartAndCompletesTheTaskAsFailedAfterTheGrace() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)

    task.expirationHandler?()
    #expect(calls.sent.map(\.0) == ["launch", "expire"])
    #expect(task.completions.isEmpty, "Dart gets the grace to stop")

    calls.deferred.forEach { $0() }
    #expect(task.completions == [false])
    #expect(calls.idle == 1)
  }

  @Test func aTaskDartFinishedInTimeIsNotFailedByTheGraceAfterwards() {
    let (center, calls) = center()
    listen(center, calls)
    let task = FakeTask("dev.stube.photos.backup")
    center.handle(task)
    task.expirationHandler?()
    center.finished(identifier: "dev.stube.photos.backup", success: false)

    calls.deferred.forEach { $0() }
    #expect(task.completions == [false], "completed once")
  }

  @Test func aNewTaskOfTheSameIdentifierEndsTheOldOneAsFailed() {
    let (center, calls) = center()
    listen(center, calls)
    let first = FakeTask("dev.stube.photos.backup")
    let second = FakeTask("dev.stube.photos.backup")
    center.handle(first)
    center.handle(second)
    #expect(first.completions == [false])
    center.finished(identifier: "dev.stube.photos.backup", success: true)
    #expect(second.completions == [true])
  }

  @Test func whenDartIsGoneTheNextTaskAsksForAnotherEngine() {
    let (center, calls) = center()
    listen(center, calls)
    center.dartIsGone()
    center.handle(FakeTask("dev.stube.photos.refresh"))
    #expect(calls.engines == 1)
    #expect(calls.sent.isEmpty)
  }
}
