import Flutter
import Testing
import UIKit

@testable import Runner

struct RunnerTests {
  private let expectation = AuthenticationCallbackExpectation(
    scheme: "dev.stube.general.auth",
    path: "/oauth/callback",
    state: "state-1"
  )

  @Test func refusedStartWinsOverSynchronousAndLateCallbacks() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(
      accepted: false,
      completesDuringStart: .success(callbackURL)
    )
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []
    fake.duringStart = {
      fake.complete(.success(callbackURL))
    }

    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: expectation,
      makeSession: {
        fake.install($0)
        return fake
      },
      completion: { outcomes.append($0) }
    )
    fake.complete(.success(callbackURL))

    #expect(fake.startCount == 1)
    #expect(fake.cancelCount == 1)
    #expect(outcomes.count == 1)
    #expect(outcomes == [.failure(.sessionStartRejected)])
  }

  @Test func acceptedSynchronousCallbackAndLateCallbackCompleteOnlyOnce() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(
      accepted: true,
      completesDuringStart: .success(callbackURL)
    )
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []

    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: expectation,
      makeSession: {
        fake.install($0)
        return fake
      },
      completion: { outcomes.append($0) }
    )
    fake.complete(.success(callbackURL))

    #expect(fake.startCount == 1)
    #expect(outcomes == [.success(callbackURL)])
  }

  @Test func invalidTerminalSessionCallbacksFailExactlyOnce() {
    let invalidURLs = [
      URL(string: "dev.stube.photos.auth:/oauth/callback?state=state-1")!,
      URL(string: "dev.stube.general.auth:/open?state=state-1")!,
      URL(string: "dev.stube.general.auth://evil.example/oauth/callback?state=state-1")!,
      URL(string: "dev.stube.general.auth:/oauth/callback")!,
      URL(string: "dev.stube.general.auth:/oauth/callback?state=state-1&state=state-1")!,
      URL(string: "dev.stube.general.auth:/oauth/callback?state=wrong")!,
    ]

    for invalidURL in invalidURLs {
      let coordinator = AuthenticationSessionCoordinator()
      let fake = FakeAuthenticationSession(accepted: true)
      var outcomes: [AuthenticationSessionCoordinator.Outcome] = []
      coordinator.start(
        presentationAnchorAvailable: true,
        expectation: expectation,
        makeSession: {
          fake.install($0)
          return fake
        },
        completion: { outcomes.append($0) }
      )

      fake.complete(.success(invalidURL))
      fake.complete(.success(callbackURL))

      #expect(outcomes.count == 1)
      #expect(outcomes == [.failure(.invalidCallback)])
    }
  }

  @Test func acceptedSessionCancellationStaysDistinctFromLaunchFailure() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(accepted: true)
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []

    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: expectation,
      makeSession: {
        fake.install($0)
        return fake
      },
      completion: { outcomes.append($0) }
    )
    fake.complete(.failure(.cancelled))
    fake.complete(.success(callbackURL))

    #expect(fake.startCount == 1)
    #expect(outcomes == [.failure(.cancelled)])
  }

  @Test func missingAnchorFailsWithoutCreatingASession() {
    let coordinator = AuthenticationSessionCoordinator()
    var factoryCalled = false
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []

    coordinator.start(
      presentationAnchorAvailable: false,
      expectation: expectation,
      makeSession: { _ in
        factoryCalled = true
        return FakeAuthenticationSession(accepted: true)
      },
      completion: { outcomes.append($0) }
    )

    #expect(!factoryCalled)
    #expect(outcomes == [.failure(.presentationAnchorMissing)])
  }
}

private let callbackURL = URL(
  string: "dev.stube.general.auth:/oauth/callback?code=code-1&state=state-1&iss=https%3A%2F%2Fhome.example.org"
)!

private final class FakeAuthenticationSession: NativeAuthenticationSession {
  private let accepted: Bool
  private let completesDuringStart: AuthenticationSessionCoordinator.Outcome?
  private var completion: AuthenticationSessionCoordinator.Completion?
  var duringStart: (() -> Void)?
  private(set) var startCount = 0
  private(set) var cancelCount = 0

  init(
    accepted: Bool,
    completesDuringStart: AuthenticationSessionCoordinator.Outcome? = nil
  ) {
    self.accepted = accepted
    self.completesDuringStart = completesDuringStart
  }

  func install(_ completion: @escaping AuthenticationSessionCoordinator.Completion) {
    self.completion = completion
  }

  func start() -> Bool {
    startCount += 1
    duringStart?()
    if let completesDuringStart {
      completion?(completesDuringStart)
    }
    return accepted
  }

  func cancel() {
    cancelCount += 1
  }

  func complete(_ outcome: AuthenticationSessionCoordinator.Outcome) {
    completion?(outcome)
  }
}
