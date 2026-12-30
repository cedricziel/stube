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

  @Test func theChosenLanguageComesBeforeThePhones() {
    #expect(ContinuedRun.speaksGerman(chosen: "de-x-formal", preferred: ["en-GB"]))
    #expect(!ContinuedRun.speaksGerman(chosen: "en", preferred: ["de-DE"]))
    #expect(ContinuedRun.speaksGerman(chosen: nil, preferred: ["fr-FR", "de-AT", "en"]))
    #expect(!ContinuedRun.speaksGerman(chosen: nil, preferred: ["fr-FR"]))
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

  @Test func whatWasSaidBeforeTheTaskStartedIsKeptAndLaterWordsFollow() {
    let (run, scheduler, _, answers) = make()
    run.hold { answers.all.append($0) }
    run.show(words: "288 left", bar: 40_000)
    let task = FakeContinued()

    scheduler.handlers[first]?(task)

    #expect(task.titles.map { $0.1 } == ["288 left"])
    #expect(task.progress.totalUnitCount == ContinuedRun.barSteps)
    #expect(task.progress.completedUnitCount == 40_000)

    run.show(words: "287 left", bar: 43_000)
    #expect(task.titles.last?.1 == "287 left")
    #expect(task.progress.completedUnitCount == 43_000)

    run.show(words: "Finishing", bar: 1_000_001)
    #expect(task.progress.completedUnitCount == ContinuedRun.barSteps, "never past the whole")
  }

  @Test func untilTheItemsAreCountedTheBarStandsAtItsStart() {
    let (run, scheduler, _, answers) = make()
    let task = started(run, scheduler, answers)
    #expect(task.titles.map { $0.1 } == [ContinuedRun.startingSubtitle])

    run.show(words: "Looking through your photos", bar: nil)

    #expect(task.titles.last?.1 == "Looking through your photos")
    #expect(task.progress.totalUnitCount == ContinuedRun.barSteps)
    #expect(task.progress.completedUnitCount == 0)
  }

  @Test func aNewRunDoesNotStartWithTheWordsOfOneTheSystemRefused() {
    let scheduler = FakeScheduler()
    scheduler.failure = NSError(domain: "BGTaskSchedulerErrorDomain", code: 1)
    let (run, _, _, answers) = make(scheduler)
    run.hold { answers.all.append($0) }
    run.show(words: "5 left", bar: 900_000)
    scheduler.failure = nil

    run.hold { answers.all.append($0) }
    let task = FakeContinued()
    scheduler.handlers["dev.stube.photos.continued.test2"]?(task)

    #expect(task.titles.map { $0.1 } == [ContinuedRun.startingSubtitle])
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
