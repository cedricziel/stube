import Flutter
import Testing
import UIKit
@testable import Runner

struct RunnerTests {

  @Test func refusedStartWinsOverLateCallbackAndCompletesOnce() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(accepted: false)
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []

    coordinator.start(
      presentationAnchorAvailable: true,
      makeSession: { fake.install($0); return fake },
      completion: { outcomes.append($0) }
    )
    fake.complete(.success(URL(string: "https://callback.invalid/path")!))

    #expect(fake.startCount == 1)
    #expect(fake.cancelCount == 1)
    #expect(outcomes == [.failure(.sessionStartRejected)])
  }

  @Test func acceptedSessionCancellationCompletesAsCancellation() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(accepted: true)
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []

    coordinator.start(
      presentationAnchorAvailable: true,
      makeSession: { fake.install($0); return fake },
      completion: { outcomes.append($0) }
    )
    fake.complete(.failure(.cancelled))

    #expect(fake.startCount == 1)
    #expect(outcomes == [.failure(.cancelled)])
  }

  @Test func missingAnchorFailsWithoutCreatingOrStartingASession() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(accepted: true)
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []

    coordinator.start(
      presentationAnchorAvailable: false,
      makeSession: { _ in fake },
      completion: { outcomes.append($0) }
    )

    #expect(fake.startCount == 0)
    #expect(outcomes == [.failure(.presentationAnchorMissing)])
  }
}

private final class FakeAuthenticationSession: NativeAuthenticationSession {
  private let accepted: Bool
  private var completion: AuthenticationSessionCoordinator.Completion?
  private(set) var startCount = 0
  private(set) var cancelCount = 0

  init(accepted: Bool) {
    self.accepted = accepted
  }

  func install(_ completion: @escaping AuthenticationSessionCoordinator.Completion) {
    self.completion = completion
  }

  func start() -> Bool {
    startCount += 1
    return accepted
  }

  func cancel() {
    cancelCount += 1
  }

  func complete(_ outcome: AuthenticationSessionCoordinator.Outcome) {
    completion?(outcome)
  }
}
