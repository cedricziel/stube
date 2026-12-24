import Foundation
import Testing

@testable import Runner

private final class FakeContinued: ContinuedTaskHandle {
  var expirationHandler: (() -> Void)?
  let progress = Progress(totalUnitCount: 0)
  private(set) var titles: [(String, String)] = []
  private(set) var completions: [Bool] = []
  func updateTitle(_ title: String, subtitle: String) { titles.append((title, subtitle)) }
  func setTaskCompleted(success: Bool) { completions.append(success) }
}

private final class FakeScheduler: ContinuedTaskScheduling {
  private(set) var submitted: [(identifier: String, title: String, subtitle: String)] = []
  private(set) var cancelled: [String] = []
  var failure: Error?
  func submit(identifier: String, title: String, subtitle: String) throws {
    if let failure { throw failure }
    submitted.append((identifier, title, subtitle))
  }
  func cancel(identifier: String) { cancelled.append(identifier) }
}

struct ContinuedRunTests {
  private func run(
    _ scheduler: FakeScheduler = FakeScheduler(), active: Bool = false
  ) -> (ContinuedRun, FakeScheduler) {
    let run = ContinuedRun(
      scheduler: scheduler, isActive: { active }, onMain: { $0() }, makeIdentifier: { "dev.stube.photos.continued.test" })
    return (run, scheduler)
  }

  @Test func theInfoPlistPermitsTheWildcardOfTheIdentifiers() {
    let permitted = Bundle.main.infoDictionary?["BGTaskSchedulerPermittedIdentifiers"] as? [String] ?? []
    #expect(permitted.contains(ContinuedRun.wildcard))
    #expect("dev.stube.photos.continued.test".hasPrefix(ContinuedRun.identifierPrefix))
  }

  @Test func holdAsksForATaskThatFailsInsteadOfWaitingInAQueue() {
    let (run, scheduler) = run()
    #expect(run.hold())
    #expect(scheduler.submitted.map(\.identifier) == ["dev.stube.photos.continued.test"])
    #expect(scheduler.submitted.first?.title == ContinuedRun.title)
  }

  @Test func aSystemThatRefusesIsSaidSoAndKeepsNothing() {
    let scheduler = FakeScheduler()
    scheduler.failure = NSError(domain: "BGTaskSchedulerErrorDomain", code: 1)
    let (run, _) = run(scheduler)
    #expect(!run.hold())
    run.release()
    #expect(scheduler.cancelled.isEmpty)
  }

  @Test func aSecondHoldAsksForNothingMore() {
    let (run, scheduler) = run()
    #expect(run.hold())
    #expect(run.hold())
    #expect(scheduler.submitted.count == 1)
  }

  @Test func progressReachesTheTaskOnceItStartsAndAfterwards() {
    let (run, _) = run()
    let task = FakeContinued()
    #expect(run.hold())
    run.show(done: 3, total: 10)

    run.started(task, identifier: "dev.stube.photos.continued.test")

    #expect(task.progress.totalUnitCount == 10)
    #expect(task.progress.completedUnitCount == 3)
    #expect(task.titles.last?.1 == "3 of 10")

    run.show(done: 12, total: 10)
    #expect(task.progress.completedUnitCount == 10, "never past the total")
  }

  @Test func withoutATotalSomethingStillMoves() {
    let (run, _) = run()
    let task = FakeContinued()
    #expect(run.hold())
    run.started(task, identifier: "dev.stube.photos.continued.test")

    run.show(done: 0, total: nil)
    let before = task.progress.totalUnitCount
    run.show(done: 7, total: nil)

    #expect(before >= 1)
    #expect(task.progress.completedUnitCount == 7)
    #expect(task.progress.totalUnitCount > 7)
    #expect(task.titles.last?.1 == "7 so far")
  }

  @Test func releaseEndsAStartedTaskAsDone() {
    let (run, scheduler) = run()
    let task = FakeContinued()
    #expect(run.hold())
    run.started(task, identifier: "dev.stube.photos.continued.test")

    run.release()

    #expect(task.completions == [true])
    #expect(scheduler.cancelled.isEmpty)
    #expect(run.hold(), "a later run asks again")
    #expect(scheduler.submitted.count == 2)
  }

  @Test func releaseBeforeTheTaskStartedTakesTheRequestBack() {
    let (run, scheduler) = run()
    #expect(run.hold())

    run.release()

    #expect(scheduler.cancelled == ["dev.stube.photos.continued.test"])
  }

  @Test func aTaskNobodyAskedForIsHandedBackAtOnce() {
    let (run, _) = run()
    let stray = FakeContinued()

    run.started(stray, identifier: "dev.stube.photos.continued.other")
    #expect(stray.completions == [true])

    #expect(run.hold())
    let other = FakeContinued()
    run.started(other, identifier: "dev.stube.photos.continued.other")
    #expect(other.completions == [true])
  }

  @Test func theSystemTakingTheTaskBackWhileTheAppIsAwayCutsTheRunOff() {
    let (run, _) = run(active: false)
    var lost = 0
    run.onLost = { lost += 1 }
    let task = FakeContinued()
    #expect(run.hold())
    run.started(task, identifier: "dev.stube.photos.continued.test")

    task.expirationHandler?()

    #expect(task.completions == [false])
    #expect(lost == 1)
    run.release()
    #expect(task.completions == [false], "nothing is completed twice")
  }

  @Test func theSystemTakingTheTaskBackInFrontOfThePersonLeavesTheRunGoing() {
    let (run, _) = run(active: true)
    var lost = 0
    run.onLost = { lost += 1 }
    let task = FakeContinued()
    #expect(run.hold())
    run.started(task, identifier: "dev.stube.photos.continued.test")

    task.expirationHandler?()

    #expect(task.completions == [false])
    #expect(lost == 0)
  }
}
