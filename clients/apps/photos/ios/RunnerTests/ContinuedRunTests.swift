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
  private(set) var registered: [String] = []
  private(set) var submitted: [(identifier: String, title: String, subtitle: String)] = []
  private(set) var cancelled: [String] = []
  var handlers: [String: (ContinuedTaskHandle) -> Void] = [:]
  var registers = true
  var failure: Error?
  /// Every call in order, so a test can see that a registration came before its submit.
  private(set) var calls: [String] = []

  func register(identifier: String, handler: @escaping (ContinuedTaskHandle) -> Void) -> Bool {
    calls.append("register")
    guard registers else { return false }
    registered.append(identifier)
    handlers[identifier] = handler
    return true
  }

  func submit(identifier: String, title: String, subtitle: String) throws {
    calls.append("submit")
    if let failure { throw failure }
    submitted.append((identifier, title, subtitle))
  }

  func cancel(identifier: String) { cancelled.append(identifier) }
}

/// What the system's clock would run: the test fires it.
private final class Timers {
  private(set) var pending: [() -> Void] = []
  func schedule(_ seconds: TimeInterval, _ work: @escaping () -> Void) { pending.append(work) }
  func fireAll() {
    let due = pending
    pending = []
    for work in due { work() }
  }
}

private final class Counter {
  var identifiers = 0
  func next() -> String {
    identifiers += 1
    return "dev.stube.photos.continued.test\(identifiers)"
  }
}

private final class Answers {
  var all: [Bool] = []
}

struct ContinuedRunTests {
  private let first = "dev.stube.photos.continued.test1"

  private func make(
    _ scheduler: FakeScheduler = FakeScheduler()
  ) -> (ContinuedRun, FakeScheduler, Timers, Answers) {
    let timers = Timers()
    let counter = Counter()
    let run = ContinuedRun(
      scheduler: scheduler, onMain: { $0() }, makeIdentifier: { counter.next() },
      after: { timers.schedule($0, $1) })
    return (run, scheduler, timers, Answers())
  }

  /// A hold the system has started: the answer is in.
  private func started(
    _ run: ContinuedRun, _ scheduler: FakeScheduler, _ answers: Answers
  ) -> FakeContinued {
    let task = FakeContinued()
    run.hold { answers.all.append($0) }
    scheduler.handlers[first]?(task)
    return task
  }

  @Test func theInfoPlistPermitsTheWildcardOfTheIdentifiers() {
    let permitted =
      Bundle.main.infoDictionary?["BGTaskSchedulerPermittedIdentifiers"] as? [String] ?? []
    #expect(permitted.contains(ContinuedRun.wildcard))
    #expect(first.hasPrefix(ContinuedRun.identifierPrefix))
  }

  @Test func holdRegistersTheExactIdentifierBeforeItAsksForATaskThatFailsInsteadOfWaiting() {
    let (run, scheduler, _, answers) = make()

    run.hold { answers.all.append($0) }

    #expect(scheduler.calls == ["register", "submit"])
    #expect(scheduler.registered == [first])
    #expect(scheduler.submitted.map(\.identifier) == [first])
    #expect(scheduler.submitted.first?.title == ContinuedRun.title)
  }

  @Test func theAnswerComesOnlyOnceTheSystemHasStartedTheTask() {
    let (run, scheduler, _, answers) = make()
    let task = FakeContinued()

    run.hold { answers.all.append($0) }
    #expect(answers.all.isEmpty, "accepted is not started")

    scheduler.handlers[first]?(task)
    #expect(answers.all == [true])
  }

  @Test func aTaskTheSystemNeverStartsIsTakenBackAndAnsweredNo() {
    let (run, scheduler, timers, answers) = make()
    run.hold { answers.all.append($0) }

    timers.fireAll()

    #expect(answers.all == [false])
    #expect(scheduler.cancelled == [first])
    // A late start of that request is handed back, never held.
    let late = FakeContinued()
    scheduler.handlers[first]?(late)
    #expect(late.completions == [true])
    // The next press asks again, with an identifier of its own.
    run.hold { answers.all.append($0) }
    #expect(scheduler.registered == [first, "dev.stube.photos.continued.test2"])
  }

  @Test func theTimeoutOfATaskThatStartedChangesNothing() {
    let (run, scheduler, timers, answers) = make()
    let task = started(run, scheduler, answers)

    timers.fireAll()

    #expect(answers.all == [true])
    #expect(scheduler.cancelled.isEmpty)
    #expect(task.completions.isEmpty)
  }

  @Test func anIdentifierTheSystemWillNotRegisterSubmitsNothing() {
    let scheduler = FakeScheduler()
    scheduler.registers = false
    let (run, _, _, answers) = make(scheduler)

    run.hold { answers.all.append($0) }

    #expect(answers.all == [false])
    #expect(scheduler.submitted.isEmpty)
    #expect(scheduler.calls == ["register"])
  }

  @Test func aSystemThatRefusesIsSaidSoAndKeepsNothing() {
    let scheduler = FakeScheduler()
    scheduler.failure = NSError(domain: "BGTaskSchedulerErrorDomain", code: 1)
    let (run, _, _, answers) = make(scheduler)

    run.hold { answers.all.append($0) }
    run.release()

    #expect(answers.all == [false])
    #expect(scheduler.cancelled.isEmpty)
  }

  @Test func aSecondHoldAsksForNothingMoreAndGetsTheSameAnswer() {
    let (run, scheduler, _, answers) = make()
    run.hold { answers.all.append($0) }
    run.hold { answers.all.append($0) }
    #expect(scheduler.submitted.count == 1)

    scheduler.handlers[first]?(FakeContinued())
    #expect(answers.all == [true, true])

    run.hold { answers.all.append($0) }
    #expect(answers.all == [true, true, true])
    #expect(scheduler.submitted.count == 1)
  }

  @Test func progressReachesTheTaskOnceItStartsAndAfterwards() {
    let (run, scheduler, _, answers) = make()
    run.hold { answers.all.append($0) }
    run.show(done: 3, total: 10)
    let task = FakeContinued()

    scheduler.handlers[first]?(task)

    #expect(task.progress.totalUnitCount == 10)
    #expect(task.progress.completedUnitCount == 3)
    #expect(task.titles.last?.1 == "3 of 10")

    run.show(done: 12, total: 10)
    #expect(task.progress.completedUnitCount == 10, "never past the total")
  }

  @Test func bytesInsideAnItemMoveTheProgressWhileTheWordsCountItems() {
    let (run, scheduler, _, answers) = make()
    let task = started(run, scheduler, answers)

    run.show(done: 3, total: 10, bytes: 1_000, bytesTotal: 100_000)
    #expect(task.progress.totalUnitCount == 100_000)
    #expect(task.progress.completedUnitCount == 1_000)
    #expect(task.titles.last?.1 == "3 of 10")

    // The same item, further on: the system sees movement though no item finished.
    run.show(done: 3, total: 10, bytes: 40_000, bytesTotal: 100_000)
    #expect(task.progress.completedUnitCount == 40_000)
    #expect(task.titles.last?.1 == "3 of 10")

    run.show(done: 10, total: 10, bytes: 150_000, bytesTotal: 100_000)
    #expect(task.progress.completedUnitCount == 100_000, "never past the total")
  }

  @Test func withoutATotalSomethingStillMoves() {
    let (run, scheduler, _, answers) = make()
    let task = started(run, scheduler, answers)

    run.show(done: 0, total: nil)
    let before = task.progress.totalUnitCount
    run.show(done: 7, total: nil)

    #expect(before >= 1)
    #expect(task.progress.completedUnitCount == 7)
    #expect(task.progress.totalUnitCount > 7)
    #expect(task.titles.last?.1 == "7 so far")
  }

  @Test func releaseEndsAStartedTaskAsDone() {
    let (run, scheduler, _, answers) = make()
    let task = started(run, scheduler, answers)

    run.release()

    #expect(task.completions == [true])
    #expect(scheduler.cancelled.isEmpty)
    run.hold { answers.all.append($0) }
    #expect(scheduler.submitted.count == 2, "a later run asks again")
  }

  @Test func releaseBeforeTheTaskStartedTakesTheRequestBackAndAnswersNo() {
    let (run, scheduler, _, answers) = make()
    run.hold { answers.all.append($0) }

    run.release()

    #expect(scheduler.cancelled == [first])
    #expect(answers.all == [false])
  }

  @Test func aTaskNobodyAskedForIsHandedBackAtOnce() {
    let (run, _, _, _) = make()
    let stray = FakeContinued()

    run.started(stray, identifier: "dev.stube.photos.continued.other")

    #expect(stray.completions == [true])
  }

  @Test func theSystemTakingTheTaskBackAlwaysTellsDart() {
    let (run, scheduler, _, answers) = make()
    var lost = 0
    run.onLost = { lost += 1 }
    let task = started(run, scheduler, answers)

    task.expirationHandler?()

    #expect(task.completions == [false])
    #expect(lost == 1, "also while Photos is in front: Dart stops promising, and goes on only then")
    run.release()
    #expect(task.completions == [false], "nothing is completed twice")
  }
}
