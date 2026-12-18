import Flutter
import Testing
import UIKit

@testable import Runner

struct RunnerTests {
  private let expectation = AuthenticationCallbackExpectation(
    host: "stube.58lab.org",
    path: "/oauth/app-callback/general",
    state: "state-1"
  )

  @Test func refusedStartWinsOverSynchronousAndLateCallbacks() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(
      accepted: false,
      completesDuringStart: .success(callbackURL)
    )
    var creationActivityClaimed = false
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []
    fake.duringStart = {
      _ = coordinator.handleUserActivity(activity(callbackURL))
      fake.complete(.success(callbackURL))
    }

    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: expectation,
      makeSession: {
        creationActivityClaimed = coordinator.handleUserActivity(activity(callbackURL))
        fake.install($0)
        return fake
      },
      completion: { outcomes.append($0) }
    )
    fake.complete(.success(callbackURL))
    let lateActivityConsumed = coordinator.handleUserActivity(activity(callbackURL))

    #expect(fake.startCount == 1)
    #expect(fake.cancelCount == 1)
    #expect(creationActivityClaimed)
    #expect(lateActivityConsumed)
    #expect(outcomes.count == 1)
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
      string: "https://other.example.org/oauth/app-callback/general?code=code-1&state=state-1"
    )!
    let wrongPath = URL(
      string: "https://stube.58lab.org/oauth/app-callback/general?code=code-1&state=state-1"
    )!
    let wrongState = URL(
      string: "https://stube.58lab.org/oauth/app-callback/general?code=code-1&state=other"
    )!
    let wrongPort = URL(
      string: "https://stube.58lab.org:8443/oauth/app-callback/general?code=code-1&state=state-1"
    )!
    #expect(!coordinator.handleUserActivity(activity(wrongOrigin)))
    #expect(!coordinator.handleUserActivity(activity(wrongPath)))
    #expect(!coordinator.handleUserActivity(activity(wrongState)))
    #expect(!coordinator.handleUserActivity(activity(wrongPort)))
    #expect(outcomes.isEmpty)
    #expect(coordinator.handleUserActivity(activity(callbackURL)))
    fake.complete(.success(callbackURL))
    #expect(coordinator.handleUserActivity(activity(callbackURL)))

    #expect(outcomes == [.success(callbackURL)])
  }

  @Test func explicitDefaultPortSessionCompletionIsAccepted() {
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
    fake.complete(.success(callbackURLWithExplicitDefaultPort))

    #expect(outcomes == [.success(callbackURLWithExplicitDefaultPort)])
    #expect(fake.cancelCount == 0)
  }

  @Test func activitySuccessCancelsSessionAfterClaimAndAllowsNextAttempt() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(accepted: true)
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []
    fake.duringCancel = { fake.complete(.failure(.cancelled)) }

    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: expectation,
      makeSession: {
        fake.install($0)
        return fake
      },
      completion: { outcomes.append($0) }
    )
    let claimed = coordinator.handleUserActivity(
      activity(callbackURLWithExplicitDefaultPort)
    )

    #expect(claimed)
    #expect(fake.cancelCount == 1)
    #expect(outcomes.count == 1)
    #expect(outcomes == [.success(callbackURLWithExplicitDefaultPort)])

    let nextFake = FakeAuthenticationSession(accepted: true)
    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: AuthenticationCallbackExpectation(
        host: "stube.58lab.org",
        path: "/oauth/app-callback/general",
        state: "state-2"
      ),
      makeSession: {
        nextFake.install($0)
        return nextFake
      },
      completion: { outcomes.append($0) }
    )
    #expect(nextFake.startCount == 1)
    #expect(outcomes == [.success(callbackURLWithExplicitDefaultPort)])
  }

  @Test func startupBufferedActivityCancelsAfterAcceptAndIgnoresCancelCallback() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(accepted: true)
    var claimedDuringStart = false
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []
    fake.duringStart = {
      claimedDuringStart = coordinator.handleUserActivity(
        activity(callbackURLWithExplicitDefaultPort)
      )
    }
    fake.duringCancel = { fake.complete(.failure(.cancelled)) }

    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: expectation,
      makeSession: {
        fake.install($0)
        return fake
      },
      completion: { outcomes.append($0) }
    )

    #expect(claimedDuringStart)
    #expect(fake.cancelCount == 1)
    #expect(outcomes.count == 1)
    #expect(outcomes == [.success(callbackURLWithExplicitDefaultPort)])
  }

  @Test func unmatchedActivitiesAreForwardedAndLeaveTheAttemptPending() {
    let coordinator = AuthenticationSessionCoordinator()
    let fake = FakeAuthenticationSession(accepted: true)
    var outcomes: [AuthenticationSessionCoordinator.Outcome] = []
    var forwarded: [NSUserActivity] = []

    coordinator.start(
      presentationAnchorAvailable: true,
      expectation: expectation,
      makeSession: {
        fake.install($0)
        return fake
      },
      completion: { outcomes.append($0) }
    )
    let unrelated = activity(
      URL(string: "https://example.org/a/deep/link?state=not-this-attempt")!
    )

    AuthenticationActivityRouter.forwardUnlessClaimed(
      unrelated,
      handle: coordinator.handleUserActivity,
      forward: { forwarded.append($0) }
    )

    #expect(forwarded.count == 1)
    #expect(forwarded.first === unrelated)
    #expect(outcomes.isEmpty)
    #expect(coordinator.handleUserActivity(activity(callbackURL)))
    #expect(outcomes == [.success(callbackURL)])
  }

  @Test func invalidTerminalSessionCallbacksFailExactlyOnce() {
    let invalidURLs = [
      URL(string: "https://other.example.org/oauth/app-callback/general?state=state-1")!,
      URL(string: "https://stube.58lab.org/oauth/app-callback/general?state=state-1")!,
      URL(string: "https://stube.58lab.org/oauth/app-callback/general")!,
      URL(string: "https://stube.58lab.org/oauth/app-callback/general?state=state-1&state=state-1")!,
      URL(string: "https://stube.58lab.org/oauth/app-callback/general?state=wrong")!,
      URL(string: "https://stube.58lab.org:8443/oauth/app-callback/general?state=state-1")!,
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
    "https://stube.58lab.org/oauth/app-callback/general?code=code-1&state=state-1&"
    + "iss=https%3A%2F%2Fhome.example.org"
)!
private let callbackURLWithExplicitDefaultPort = URL(
  string:
    "https://stube.58lab.org:443/oauth/app-callback/general?code=code-1&state=state-1&"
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
  var duringStart: (() -> Void)?
  var duringCancel: (() -> Void)?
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
    duringCancel?()
  }

  func complete(_ outcome: AuthenticationSessionCoordinator.Outcome) {
    completion?(outcome)
  }
}
