import Flutter
import Testing
import UIKit
@testable import Runner

struct RunnerTests {
  private let expectation = AuthenticationCallbackExpectation(
    host: "stube.58lab.org",
    path: "/oauth/app-callback/photos",
    state: "state-1"
  )

  @Test func refusedStartWinsOverSynchronousAndLateCallbacks() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(
      accepted: false,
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
    let lateActivityConsumed = coordinator.handleUserActivity(activity(callbackURL))

    #expect(fake.startCount == 1)
    #expect(fake.cancelCount == 1)
    #expect(lateActivityConsumed)
    #expect(outcomes == [.failure(.sessionStartRejected)])
  }

  @Test func acceptedSynchronousCallbackAndLateActivityCompleteOnlyOnce() {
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
    let lateActivityConsumed = coordinator.handleUserActivity(activity(callbackURL))

    #expect(fake.startCount == 1)
    #expect(lateActivityConsumed)
    #expect(outcomes == [.success(callbackURL)])
  }

  @Test func mismatchedActivitiesAreIgnoredAndMatchingActivityCompletesOnce() {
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

    let wrongOrigin = URL(
      string: "https://other.example.org/oauth/app-callback/photos?code=code-1&state=state-1"
    )!
    let wrongPath = URL(
      string: "https://stube.58lab.org/oauth/app-callback/general?code=code-1&state=state-1"
    )!
    let wrongState = URL(
      string: "https://stube.58lab.org/oauth/app-callback/photos?code=code-1&state=other"
    )!
    #expect(!coordinator.handleUserActivity(activity(wrongOrigin)))
    #expect(!coordinator.handleUserActivity(activity(wrongPath)))
    #expect(!coordinator.handleUserActivity(activity(wrongState)))
    #expect(outcomes.isEmpty)
    #expect(coordinator.handleUserActivity(activity(callbackURL)))
    fake.complete(.success(callbackURL))
    #expect(coordinator.handleUserActivity(activity(callbackURL)))

    #expect(outcomes == [.success(callbackURL)])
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
    let lateActivityConsumed = coordinator.handleUserActivity(activity(callbackURL))

    #expect(fake.startCount == 1)
    #expect(lateActivityConsumed)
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
  string:
    "https://stube.58lab.org/oauth/app-callback/photos?code=code-1&state=state-1&"
    + "iss=https%3A%2F%2Fhome.example.org"
)!

private func activity(_ url: URL) -> NSUserActivity {
  let activity = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
  activity.webpageURL = url
  return activity
}

private final class FakeAuthenticationSession: NativeAuthenticationSession {
  private let accepted: Bool
  private let completesDuringStart: AuthenticationSessionCoordinator.Outcome?
  private var completion: AuthenticationSessionCoordinator.Completion?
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
