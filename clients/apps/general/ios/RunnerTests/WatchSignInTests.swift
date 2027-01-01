import Foundation
import Testing

@testable import Runner

private let server = "https://home.example"

/// The Keychain of one Watch.
final class WatchMemory: WatchSignInStore, @unchecked Sendable {
  private let lock = NSLock()
  private var kept: StoredWatchSignIn?
  private var locked = false

  init(_ token: String? = nil) { kept = token.map { Self.signIn($0) } }

  static func signIn(_ token: String) -> StoredWatchSignIn {
    StoredWatchSignIn(
      server: server, household: "home", name: "Flat", account: "me", refreshToken: token)
  }

  var token: String? { lock.withLock { kept?.refreshToken } }
  func lockWatch(_ locked: Bool) { lock.withLock { self.locked = locked } }

  func read() throws -> StoredWatchSignIn? { lock.withLock { kept } }
  func save(_ signIn: StoredWatchSignIn?) throws {
    try lock.withLock {
      if locked { throw CocoaError(.fileWriteNoPermission) }
      kept = signIn
    }
  }
}

/// A token endpoint where each token works once, and the time.
final class WatchTokens: @unchecked Sendable {
  enum Trouble { case lostReply, noConnection, status(Int) }

  private let lock = NSLock()
  private var good: Set<String>
  private var count = 0
  private var forms: [String] = []
  private var troubles: [Trouble] = []
  private var time = Date(timeIntervalSince1970: 1_000_000)
  /// Looks at the Keychain when a request arrives.
  var arrived: @Sendable () -> Void = {}

  init(_ good: Set<String>) { self.good = good }

  var asked: [String] { lock.withLock { forms } }
  var now: Date { lock.withLock { time } }
  func wait(_ seconds: TimeInterval) { lock.withLock { time += seconds } }
  func next(_ trouble: Trouble...) { lock.withLock { troubles = trouble } }

  func send(_ request: URLRequest) async throws -> (Data, Int) {
    arrived()
    await Task.yield()
    return try lock.withLock {
      let trouble = troubles.isEmpty ? nil : troubles.removeFirst()
      if case .noConnection = trouble {
        throw WatchSignIn.Unsent(cause: URLError(.notConnectedToInternet))
      }
      let form = String(decoding: request.httpBody ?? Data(), as: UTF8.self)
      forms.append(request.url!.path + "?" + form.removingPercentEncoding!)
      if case .status(let status) = trouble { return (Data(), status) }
      let used = form.components(separatedBy: "=").last!
      if request.url!.path == "/oauth/revoke" {
        good.remove(used)
        return (Data(), 200)
      }
      guard good.remove(used) != nil else { return (Data(#"{"error":"invalid_grant"}"#.utf8), 400) }
      count += 1
      good.insert("r\(count)")
      if case .lostReply = trouble { throw URLError(.networkConnectionLost) }
      let body = #"{"access_token":"a\#(count)","refresh_token":"r\#(count)","expires_in":600}"#
      return (Data(body.utf8), 200)
    }
  }
}

private func signIn(_ store: WatchMemory, _ tokens: WatchTokens) -> WatchSignIn {
  WatchSignIn(store: store, now: { tokens.now }, send: { try await tokens.send($0) })
}

private func access(_ signIn: WatchSignIn, fresh: Bool = false) async throws -> String? {
  try await signIn.client(fresh: fresh).listTaskListsRequest()
    .value(forHTTPHeaderField: "Authorization")
}

private func handOver(_ code: String = "code", server: String = server) -> [String: Any] {
  [
    "directOn": [
      "code": code, "server": server, "household": "home", "name": "Flat", "account": "me",
    ]
  ]
}

/// Lets a test reach the sign-in from inside its own request.
private final class Holder: @unchecked Sendable { var signIn: WatchSignIn? }

struct WatchSignInTests {
  @Test func turnedOffWhileRedeeming() async throws {
    let (store, tokens, holder) = (WatchMemory(), WatchTokens(["code"]), Holder())
    let signIn = WatchSignIn(store: store, now: { tokens.now }) { request in
      let answer = try await tokens.send(request)
      if request.url?.path == "/oauth/token" {
        _ = await holder.signIn?.answer(["directOff": ""])
      }
      return answer
    }
    holder.signIn = signIn
    #expect(await signIn.answer(handOver()) == "refused")
    #expect(store.token == nil)
    #expect(tokens.asked.last == "/oauth/revoke?client_id=stube-watch&token=r1")
    holder.signIn = nil
  }

  @Test func redeemsOnce() async throws {
    let (store, tokens) = (WatchMemory(), WatchTokens(["code"]))
    let signIn = signIn(store, tokens)
    #expect(await signIn.answer(handOver()) == "on")
    #expect(try store.read() == WatchMemory.signIn("r1"))
    #expect(
      tokens.asked == [
        "/oauth/token?grant_type=urn:ietf:params:oauth:grant-type:device_code"
          + "&client_id=stube-watch&device_code=code"
      ])
    #expect(try await access(signIn) == "Bearer a1")
    #expect(tokens.asked.count == 1)
    #expect(await signIn.answer(handOver()) == "refused")
    #expect(store.token == "r1")
  }

  @Test func sayWhyItDidNotConnect() async throws {
    let (store, tokens) = (WatchMemory(), WatchTokens(["code"]))
    let signIn = signIn(store, tokens)
    #expect(await signIn.answer(handOver(server: "http://home.example")) == "address")
    #expect(tokens.asked.isEmpty)
    tokens.next(.noConnection, .status(503))
    #expect(await signIn.answer(handOver()) == "address")
    #expect(await signIn.answer(handOver()) == "refused")
    #expect(await signIn.answer(["directOn": ["code": "code", "server": server]]) == "refused")
    #expect(await signIn.answer(["invalidate": "x"]) == nil)
    #expect(store.token == nil)
  }

  @Test func connectingAgainEndsTheOldSignIn() async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens(["r0", "code"]))
    #expect(await signIn(store, tokens).answer(handOver()) == "on")
    #expect(store.token == "r1")
    #expect(tokens.asked.last == "/oauth/revoke?client_id=stube-watch&token=r0")
  }

  @Test func oneRenewalAtATime() async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens(["r0"]))
    let signIn = signIn(store, tokens)
    async let first = access(signIn)
    async let second = access(signIn)
    #expect(try await [first, second] == ["Bearer a1", "Bearer a1"])
    #expect(tokens.asked.count == 1)
    tokens.wait(600)
    #expect(try await access(signIn) == "Bearer a2")
    #expect(try await access(signIn, fresh: true) == "Bearer a3")
  }

  @Test func storesBeforeUse() async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens(["r0"]))
    let signIn = signIn(store, tokens)
    // The Watch locks while the request is under way.
    tokens.arrived = { store.lockWatch(true) }
    await #expect(throws: CocoaError.self) { try await access(signIn) }
    tokens.arrived = {}
    await #expect(throws: CocoaError.self) { try await access(signIn) }
    #expect(tokens.asked.count == 1)
    store.lockWatch(false)
    #expect(try await access(signIn) == "Bearer a2")
    #expect(store.token == "r2")
    #expect(tokens.asked.last?.hasSuffix("refresh_token=r1") == true)
  }

  @Test(arguments: [59.0, 60])
  func lateRetryIsNotSent(seconds: TimeInterval) async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens(["r0"]))
    tokens.next(.lostReply)
    await #expect(throws: URLError.self) { try await access(signIn(store, tokens)) }
    tokens.wait(seconds)
    // The app was closed in between.
    await #expect(throws: WatchSignIn.Failure.ended) { try await access(signIn(store, tokens)) }
    #expect(tokens.asked.count == (seconds < 60 ? 2 : 1))
    #expect(store.token == nil)
  }

  @Test func aRequestThatNeverLeftEndsNothing() async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens(["r0"]))
    let signIn = signIn(store, tokens)
    for trouble in [WatchTokens.Trouble.noConnection, .status(503)] {
      tokens.next(trouble)
      await #expect(throws: (any Error).self) { try await access(signIn) }
      #expect(store.token == "r0")
      tokens.wait(3600)
    }
    #expect(try await access(signIn) == "Bearer a1")
  }

  @Test func endedSignInIsDeleted() async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens([]))
    let signIn = signIn(store, tokens)
    await #expect(throws: WatchSignIn.Failure.ended) { try await access(signIn) }
    #expect(store.token == nil)
    await #expect(throws: WatchSignIn.Failure.ended) { try await access(signIn) }
    #expect(tokens.asked.count == 1)
  }

  @Test func turningItOffEndsTheAccess() async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens(["r0"]))
    let signIn = signIn(store, tokens)
    #expect(await signIn.answer(["directOff": "1"]) == "off")
    #expect(store.token == nil)
    #expect(tokens.asked == ["/oauth/revoke?client_id=stube-watch&token=r0"])
    await #expect(throws: WatchSignIn.Failure.ended) { try await access(signIn) }
  }

  @Test func turningItOffWinsOverARenewal() async throws {
    let (store, tokens) = (WatchMemory("r0"), WatchTokens(["r0"]))
    tokens.arrived = { try? store.save(nil) }
    await #expect(throws: WatchSignIn.Failure.ended) { try await access(signIn(store, tokens)) }
    #expect(store.token == nil)
  }
}
