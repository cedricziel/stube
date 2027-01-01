import Foundation
import StubeAPI

/// What the Watch keeps of its own sign-in.
struct StoredWatchSignIn: Codable, Equatable {
  let server, household, name, account: String
  var refreshToken: String
  /// When the token was first sent, while nobody knows whether the server used it up.
  var sent: Date?

  var member: Member { Member(server: server, household: household, account: account) }
}

protocol WatchSignInStore: Sendable {
  func read() throws -> StoredWatchSignIn?
  /// Nil deletes it.
  func save(_ signIn: StoredWatchSignIn?) throws
}

/// On this device only, and readable only while it is unlocked. The widget cannot read it.
struct WatchKeychain: WatchSignInStore {
  struct Failure: Error { let status: OSStatus }

  private var query: [CFString: Any] {
    [
      kSecClass: kSecClassGenericPassword, kSecAttrService: "dev.stube.watch",
      kSecAttrAccount: "sign-in",
    ]
  }

  func read() throws -> StoredWatchSignIn? {
    var found: CFTypeRef?
    let status = SecItemCopyMatching(
      query.merging([kSecReturnData: true]) { $1 } as CFDictionary, &found)
    if status == errSecItemNotFound { return nil }
    guard status == errSecSuccess, let data = found as? Data else { throw Failure(status: status) }
    return try JSONDecoder().decode(StoredWatchSignIn.self, from: data)
  }

  func save(_ signIn: StoredWatchSignIn?) throws {
    guard let signIn else {
      let status = SecItemDelete(query as CFDictionary)
      guard [errSecSuccess, errSecItemNotFound].contains(status) else {
        throw Failure(status: status)
      }
      return
    }
    let values: [CFString: Any] = [
      kSecValueData: try JSONEncoder().encode(signIn),
      kSecAttrAccessible: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
    ]
    var status = SecItemUpdate(query as CFDictionary, values as CFDictionary)
    if status == errSecItemNotFound {
      status = SecItemAdd(query.merging(values) { $1 } as CFDictionary, nil)
    }
    guard status == errSecSuccess else { throw Failure(status: status) }
  }
}

/// The Watch's own sign-in. Hub hands over a code that works once, never a token of its own.
/// A refresh token works once too, so only the Watch app renews it, one renewal at a time.
actor WatchSignIn {
  enum Failure: Error {
    /// A member has to turn it on again in Hub.
    case ended
    /// The server answered something else than a token.
    case server
  }

  /// The request did not leave the Watch, so the server cannot have used up the token or changed
  /// anything.
  struct Unsent: Error { let cause: URLError }

  private struct Access {
    let server, token: String
    let expires: Date
  }

  private struct Answer: Decodable {
    let accessToken, refreshToken: String
    let expiresIn: Double
  }

  private struct Refusal: Decodable { let error: String }

  private static let clientID = "stube-watch"
  /// The server accepts a used token again for this long, and takes it for stolen afterwards.
  private static let retryWindow: TimeInterval = 60
  /// Renews this long before the end, so that a token outlives its request.
  private static let margin: TimeInterval = 30

  private let store: any WatchSignInStore
  private let session: URLSession
  private let now: @Sendable () -> Date
  private let send: @Sendable (URLRequest) async throws -> (Data, Int)
  private var access: Access?
  private var renewal: Task<Access, any Error>?
  /// A new refresh token that could not be stored yet.
  private var unsaved: StoredWatchSignIn?
  /// How often Hub turned it off, so that a code still on its way does not turn it on again.
  private var endings = 0

  init(store: any WatchSignInStore, session: URLSession) {
    self.init(store: store, session: session, now: { Date() }) { try await Self.post($0, session) }
  }

  init(
    store: any WatchSignInStore, session: URLSession = .shared,
    now: @escaping @Sendable () -> Date,
    send: @escaping @Sendable (URLRequest) async throws -> (Data, Int)
  ) {
    self.store = store
    self.session = session
    self.now = now
    self.send = send
  }

  /// Does what Hub asks and says what came of it. Nil if the message is about something else.
  func answer(_ message: [String: Any]) async -> String? {
    if message["directOff"] != nil {
      do { try await end() } catch { return "refused" }
      return "off"
    }
    guard let offer = message["directOn"] else { return nil }
    guard let offer = offer as? [String: String], let code = offer["code"],
      let server = offer["server"], let household = offer["household"],
      let name = offer["name"], let account = offer["account"]
    else { return "refused" }
    do {
      try await redeem(
        code,
        for: StoredWatchSignIn(
          server: server, household: household, name: name, account: account, refreshToken: ""))
      return "on"
    } catch is Unsent, is URLError, is StubeClientError {
      return "address"
    } catch {
      return "refused"
    }
  }

  private func redeem(_ code: String, for member: StoredWatchSignIn) async throws {
    var signIn = member
    let before = endings
    let (token, access) = try await ask(
      member.server, grant: "urn:ietf:params:oauth:grant-type:device_code",
      field: "device_code", code)
    signIn.refreshToken = token
    guard endings == before else {
      await revoke(signIn)
      throw Failure.ended
    }
    let old = try? store.read()
    try store.save(signIn)
    unsaved = nil
    self.access = access
    if let old { await revoke(old) }
  }

  /// Forgets the sign-in, then asks the server to end it.
  private func end() async throws {
    endings += 1
    let stored = try store.read()
    try forget()
    if let stored { await revoke(stored) }
  }

  /// Without the server, the member can still end it under their sign-ins.
  private func revoke(_ signIn: StoredWatchSignIn) async {
    guard var request = try? StubeClient.tokenRequest(origin: signIn.server, revoking: true)
    else { return }
    request.httpBody = Self.form([("client_id", Self.clientID), ("token", signIn.refreshToken)])
    _ = try? await send(request)
  }

  /// The server refused a token it had just issued.
  func forget() throws {
    access = nil
    unsaved = nil
    try store.save(nil)
  }

  /// Hub turned it off or it ended. A locked Keychain does not say so.
  func isGone() -> Bool { (try? store.read() == nil) ?? false }

  /// Sends a change and returns the status. Throws `Unsent` only if nothing left the Watch.
  func change(_ request: URLRequest) async throws -> Int { try await send(request).1 }

  func stored() throws -> StoredWatchSignIn? { try store.read() }

  /// Whether the server is back. Asks without a token, because a reply lost while the sign-in is
  /// renewed can end it.
  func serverAnswers() async -> Bool {
    guard let server = try? store.read()?.server, let url = URL(string: server),
      let (_, response) = try? await session.data(from: url.appending(path: ".well-known/stube"))
    else { return false }
    return (response as? HTTPURLResponse)?.statusCode == 200
  }

  /// A client with a working token. Ask for a `fresh` one when the server refused the last.
  func client(fresh: Bool = false) async throws -> StubeClient {
    let access = try await current(fresh: fresh)
    return try StubeClient(origin: access.server, token: access.token, session: session)
  }

  private func current(fresh: Bool) async throws -> Access {
    if let renewal { return try await renewal.value }
    if !fresh, unsaved == nil, let access,
      access.expires > now().addingTimeInterval(Self.margin)
    {
      return access
    }
    let renewal = Task { try await renew() }
    self.renewal = renewal
    defer { self.renewal = nil }
    return try await renewal.value
  }

  private func renew() async throws -> Access {
    access = nil
    guard var signIn = try unsaved ?? store.read() else { throw Failure.ended }
    let first = signIn.sent
    if let first, !(0..<Self.retryWindow).contains(now().timeIntervalSince(first)) {
      try forget()
      throw Failure.ended
    }
    // Kept before sending, because the app may close before the answer comes.
    signIn.sent = first ?? now()
    try store.save(signIn)
    unsaved = nil
    do {
      let (token, access) = try await ask(
        signIn.server, grant: "refresh_token", field: "refresh_token", signIn.refreshToken)
      // Hub ended or replaced the sign-in in the meantime, which must stay so.
      guard try isStored(signIn) else { return try await renew() }
      signIn.refreshToken = token
      signIn.sent = nil
      unsaved = signIn
      try store.save(signIn)
      unsaved = nil
      self.access = access
      return access
    } catch Failure.ended {
      if try isStored(signIn) { try forget() }
      throw Failure.ended
    } catch let error where error is Unsent || error as? Failure == .server {
      if (try? isStored(signIn)) == true {
        signIn.sent = first
        try? store.save(signIn)
      }
      throw (error as? Unsent)?.cause ?? error
    }
  }

  private func isStored(_ signIn: StoredWatchSignIn) throws -> Bool {
    try store.read()?.refreshToken == signIn.refreshToken
  }

  private func ask(
    _ server: String, grant: String, field: String, _ secret: String
  ) async throws -> (String, Access) {
    var request = try StubeClient.tokenRequest(origin: server)
    request.httpBody = Self.form([
      ("grant_type", grant), ("client_id", Self.clientID), (field, secret),
    ])
    let (data, status) = try await send(request)
    guard status == 200 else {
      let refusal = try? JSONDecoder().decode(Refusal.self, from: data)
      throw status == 400 && refusal?.error == "invalid_grant" ? Failure.ended : .server
    }
    let decoder = JSONDecoder()
    decoder.keyDecodingStrategy = .convertFromSnakeCase
    let answer = try decoder.decode(Answer.self, from: data)
    let expires = now().addingTimeInterval(answer.expiresIn)
    return (
      answer.refreshToken, Access(server: server, token: answer.accessToken, expires: expires)
    )
  }

  private static func post(_ request: URLRequest, _ session: URLSession) async throws -> (
    Data, Int
  ) {
    let sending = Sending()
    defer { sending.finish() }
    do {
      let (data, response) = try await session.data(
        for: request, delegate: NoRedirects { sending.task = $0 })
      guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
      return (data, http.statusCode)
    } catch let error as URLError where sending.task?.countOfBytesSent == 0 {
      throw Unsent(cause: error)
    }
  }

  private static func form(_ fields: [(String, String)]) -> Data {
    let escape = { (text: String) in
      text.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
    }
    return Data(fields.map { "\($0)=\(escape($1))" }.joined(separator: "&").utf8)
  }
}

/// A change or a request to the token endpoint. It keeps the app running until the answer is there,
/// because the wrist often goes down first, and a lost answer can end the sign-in.
private final class Sending: @unchecked Sendable {
  private let lock = NSLock()
  private let done = DispatchSemaphore(value: 0)
  private var started: URLSessionTask?

  var task: URLSessionTask? {
    get { lock.withLock { started } }
    set { lock.withLock { started = newValue } }
  }

  init() {
    ProcessInfo.processInfo.performExpiringActivity(withReason: "request") { [done] expired in
      // The system calls a second time when the time is up.
      if expired { done.signal() } else { done.wait() }
    }
  }

  func finish() { done.signal() }
}
