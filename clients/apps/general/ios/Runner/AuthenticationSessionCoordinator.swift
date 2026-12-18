import AuthenticationServices
import Flutter
import UIKit

struct AuthenticationCallbackExpectation {
  let host: String
  let path: String
  let state: String

  func matches(_ url: URL) -> Bool {
    guard
      let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
      parts.scheme?.lowercased() == "https",
      parts.host?.lowercased() == host.lowercased(),
      parts.path == path,
      parts.port == nil || parts.port == 443,
      parts.user == nil,
      parts.password == nil
    else {
      return false
    }
    let states = parts.queryItems?.filter { $0.name == "state" } ?? []
    return states.count == 1 && states[0].value == state
  }
}

enum AuthenticationSessionFailure: Error, Equatable {
  case presentationAnchorMissing
  case sessionStartRejected
  case cancelled
  case invalidCallback
  case sessionFailed

  var flutterCode: String {
    switch self {
    case .presentationAnchorMissing:
      return "AUTH_PRESENTATION_ANCHOR_MISSING"
    case .sessionStartRejected:
      return "AUTH_SESSION_START_REJECTED"
    case .cancelled:
      return "AUTH_SESSION_CANCELLED"
    case .invalidCallback:
      return "AUTH_CALLBACK_INVALID"
    case .sessionFailed:
      return "AUTH_SESSION_FAILED"
    }
  }
}

protocol NativeAuthenticationSession: AnyObject {
  func start() -> Bool
  func cancel()
}

final class AuthenticationSessionCoordinator {
  typealias Outcome = Result<URL, AuthenticationSessionFailure>
  typealias Completion = (Outcome) -> Void
  typealias SessionFactory = (@escaping Completion) -> NativeAuthenticationSession?

  private enum DeliverySource: Equatable {
    case session
    case userActivity
  }

  private struct DeferredOutcome {
    let outcome: Outcome
    let source: DeliverySource
  }

  private final class Attempt {
    let expectation: AuthenticationCallbackExpectation
    let completion: Completion
    var session: NativeAuthenticationSession?
    var isStarting = false
    var deferredOutcome: DeferredOutcome?

    init(expectation: AuthenticationCallbackExpectation, completion: @escaping Completion) {
      self.expectation = expectation
      self.completion = completion
    }
  }

  private var attempts: [UUID: Attempt] = [:]
  private var finishedExpectations: [AuthenticationCallbackExpectation] = []

  func start(
    presentationAnchorAvailable: Bool,
    expectation: AuthenticationCallbackExpectation,
    makeSession: SessionFactory,
    completion: @escaping Completion
  ) {
    guard presentationAnchorAvailable else {
      completion(.failure(.presentationAnchorMissing))
      return
    }

    let id = UUID()
    let attempt = Attempt(expectation: expectation, completion: completion)
    attempts[id] = attempt
    let sessionCompletion: Completion = { [weak self] outcome in
      self?.receive(outcome, for: id, source: .session)
    }
    attempt.isStarting = true
    guard let session = makeSession(sessionCompletion) else {
      finish(.failure(.sessionFailed), for: id)
      return
    }
    attempt.session = session
    let accepted = session.start()

    guard accepted else {
      finish(.failure(.sessionStartRejected), for: id)
      session.cancel()
      return
    }
    attempt.isStarting = false
    if let deferredOutcome = attempt.deferredOutcome {
      finish(
        deferredOutcome.outcome,
        for: id,
        cancelSession: deferredOutcome.source == .userActivity
      )
    }
  }

  @discardableResult
  func handleUserActivity(_ activity: NSUserActivity) -> Bool {
    guard
      activity.activityType == NSUserActivityTypeBrowsingWeb,
      let url = activity.webpageURL
    else {
      return false
    }
    if finishedExpectations.contains(where: { $0.matches(url) }) {
      return true
    }
    guard let (id, _) = attempts.first(where: { $0.value.expectation.matches(url) }) else {
      return false
    }
    receive(.success(url), for: id, source: .userActivity)
    return true
  }

  private func receive(
    _ receivedOutcome: Outcome,
    for id: UUID,
    source: DeliverySource
  ) {
    guard let attempt = attempts[id] else {
      return
    }
    let outcome: Outcome
    if case .success(let url) = receivedOutcome, !attempt.expectation.matches(url) {
      outcome = .failure(.invalidCallback)
    } else {
      outcome = receivedOutcome
    }
    if attempt.isStarting {
      if attempt.deferredOutcome == nil {
        attempt.deferredOutcome = DeferredOutcome(outcome: outcome, source: source)
      }
      return
    }
    finish(outcome, for: id, cancelSession: source == .userActivity)
  }

  private func finish(
    _ outcome: Outcome,
    for id: UUID,
    cancelSession: Bool = false
  ) {
    guard let attempt = attempts.removeValue(forKey: id) else {
      return
    }
    finishedExpectations.append(attempt.expectation)
    if finishedExpectations.count > 16 {
      finishedExpectations.removeFirst()
    }
    if cancelSession {
      attempt.session?.cancel()
    }
    attempt.completion(outcome)
  }
}

final class AuthenticationMethodHandler {
  static let shared = AuthenticationMethodHandler()

  private let coordinator = AuthenticationSessionCoordinator()

  func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.general/auth",
      binaryMessenger: messenger
    )
    channel.setMethodCallHandler { [weak self] call, result in
      guard call.method == "authenticate" else {
        result(FlutterMethodNotImplemented)
        return
      }
      self?.authenticate(call.arguments, result: result)
    }
  }

  @discardableResult
  func handleUserActivity(_ activity: NSUserActivity) -> Bool {
    coordinator.handleUserActivity(activity)
  }

  private func authenticate(_ arguments: Any?, result: @escaping FlutterResult) {
    guard
      let arguments = arguments as? [String: Any],
      let urlValue = arguments["url"] as? String,
      let url = URL(string: urlValue),
      let callbackUrlScheme = arguments["callbackUrlScheme"] as? String,
      let options = arguments["options"] as? [String: Any],
      callbackUrlScheme == "https",
      let host = options["httpsHost"] as? String,
      !host.isEmpty,
      let path = options["httpsPath"] as? String,
      path.hasPrefix("/"),
      let states = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.filter({
        $0.name == "state"
      }),
      states.count == 1,
      let state = states[0].value,
      !state.isEmpty
    else {
      result(FlutterError(code: "AUTH_REQUEST_INVALID", message: nil, details: nil))
      return
    }

    let anchor = activePresentationWindow()
    let expected = AuthenticationCallbackExpectation(host: host, path: path, state: state)
    coordinator.start(
      presentationAnchorAvailable: anchor != nil,
      expectation: expected,
      makeSession: { completion in
        guard let anchor else {
          return nil
        }
        return WebAuthenticationSessionHandle(
          url: url,
          callback: .https(host: host, path: path),
          anchor: anchor,
          completion: completion
        )
      },
      completion: { outcome in
        switch outcome {
        case .success(let callback):
          result(callback.absoluteString)
        case .failure(let failure):
          result(FlutterError(code: failure.flutterCode, message: nil, details: nil))
        }
      }
    )
  }

  private func activePresentationWindow() -> UIWindow? {
    let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
    return scenes.first(where: { $0.activationState == .foregroundActive })?.windows.first(
      where: \.isKeyWindow
    )
  }
}

private final class WebAuthenticationSessionHandle: NSObject,
  NativeAuthenticationSession,
  ASWebAuthenticationPresentationContextProviding
{
  private let session: ASWebAuthenticationSession
  private let anchor: UIWindow

  init(
    url: URL,
    callback: ASWebAuthenticationSession.Callback,
    anchor: UIWindow,
    completion: @escaping AuthenticationSessionCoordinator.Completion
  ) {
    self.anchor = anchor
    session = ASWebAuthenticationSession(
      url: url,
      callback: callback,
      completionHandler: { callback, error in
        if let error {
          if case ASWebAuthenticationSessionError.canceledLogin = error {
            completion(.failure(.cancelled))
          } else {
            completion(.failure(.sessionFailed))
          }
        } else if let callback {
          completion(.success(callback))
        } else {
          completion(.failure(.sessionFailed))
        }
      }
    )
    super.init()
    session.presentationContextProvider = self
    session.prefersEphemeralWebBrowserSession = false
  }

  func start() -> Bool {
    session.start()
  }

  func cancel() {
    session.cancel()
  }

  func presentationAnchor(for session: ASWebAuthenticationSession) -> ASPresentationAnchor {
    anchor
  }
}
