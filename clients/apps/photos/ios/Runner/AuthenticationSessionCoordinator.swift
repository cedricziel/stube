import AuthenticationServices
import Flutter
import UIKit

enum AuthenticationSessionFailure: Error, Equatable {
  case presentationAnchorMissing
  case sessionStartRejected
  case cancelled
  case sessionFailed

  var flutterCode: String {
    switch self {
    case .presentationAnchorMissing:
      return "AUTH_PRESENTATION_ANCHOR_MISSING"
    case .sessionStartRejected:
      return "AUTH_SESSION_START_REJECTED"
    case .cancelled:
      return "AUTH_SESSION_CANCELLED"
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

  private final class Attempt {
    let completion: Completion
    var session: NativeAuthenticationSession?
    var isStarting = false
    var deferredOutcome: Outcome?

    init(completion: @escaping Completion) {
      self.completion = completion
    }
  }

  private var attempts: [UUID: Attempt] = [:]

  func start(
    presentationAnchorAvailable: Bool,
    makeSession: SessionFactory,
    completion: @escaping Completion
  ) {
    guard presentationAnchorAvailable else {
      completion(.failure(.presentationAnchorMissing))
      return
    }

    let id = UUID()
    let attempt = Attempt(completion: completion)
    attempts[id] = attempt
    let sessionCompletion: Completion = { [weak self] outcome in
      self?.receive(outcome, for: id)
    }

    guard let session = makeSession(sessionCompletion) else {
      finish(.failure(.sessionFailed), for: id)
      return
    }
    attempt.session = session
    attempt.isStarting = true
    let accepted = session.start()
    attempt.isStarting = false

    guard accepted else {
      finish(.failure(.sessionStartRejected), for: id)
      session.cancel()
      return
    }
    if let deferredOutcome = attempt.deferredOutcome {
      finish(deferredOutcome, for: id)
    }
  }

  private func receive(_ outcome: Outcome, for id: UUID) {
    guard let attempt = attempts[id] else {
      return
    }
    if attempt.isStarting {
      attempt.deferredOutcome = outcome
      return
    }
    finish(outcome, for: id)
  }

  private func finish(_ outcome: Outcome, for id: UUID) {
    guard let attempt = attempts.removeValue(forKey: id) else {
      return
    }
    attempt.completion(outcome)
  }
}

final class AuthenticationMethodHandler {
  private let coordinator = AuthenticationSessionCoordinator()

  func register(messenger: FlutterBinaryMessenger) {
    let channel = FlutterMethodChannel(
      name: "dev.stube.photos/auth",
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
      path.hasPrefix("/")
    else {
      result(FlutterError(code: "AUTH_REQUEST_INVALID", message: nil, details: nil))
      return
    }

    let anchor = activePresentationWindow()
    coordinator.start(
      presentationAnchorAvailable: anchor != nil,
      makeSession: { completion in
        guard let anchor else {
          return nil
        }
        let session = WebAuthenticationSessionHandle(
          url: url,
          callback: .https(host: host, path: path),
          anchor: anchor,
          completion: completion
        )
        return session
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
    let scene = scenes.first { $0.activationState == .foregroundActive }
    return scene?.windows.first { $0.isKeyWindow }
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
