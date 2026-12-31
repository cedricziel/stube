import Foundation

@testable import StubeFiles

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

final class Memory: SignInStore, @unchecked Sendable {
    private let lock = NSLock()
    private var held: StoredSignIn?
    private var broken = false

    init(_ token: String? = nil) {
        held = token.map { StoredSignIn(server: "https://home.example", refreshToken: $0) }
    }

    var token: String? { lock.withLock { held?.refreshToken } }
    func fail(_ value: Bool) { lock.withLock { broken = value } }
    func read() throws -> StoredSignIn? { lock.withLock { held } }
    func save(_ signIn: StoredSignIn?) throws {
        try lock.withLock {
            if broken { throw CocoaError(.fileWriteUnknown) }
            held = signIn
        }
    }
}

/// The token endpoint: every code and refresh token works once.
final class Tokens: @unchecked Sendable {
    private let lock = NSLock()
    private var valid: Set<String>
    private var count = 0
    private var bodies: [String] = []
    private var offline = false
    private var ended: [String] = []

    init(_ valid: Set<String>) { self.valid = valid }

    var asked: [String] { lock.withLock { bodies } }
    var revoked: [String] { lock.withLock { ended } }
    func allow(_ token: String) { lock.withLock { _ = valid.insert(token) } }
    func refuseAll() { lock.withLock { valid = [] } }
    func goOffline(_ value: Bool) { lock.withLock { offline = value } }

    func send(_ request: URLRequest) async throws -> (Data, Int) {
        // Long enough for a second caller to arrive.
        try await Task.sleep(for: .milliseconds(20))
        return try lock.withLock {
            if offline { throw URLError(.notConnectedToInternet) }
            let body = String(decoding: request.httpBody ?? Data(), as: UTF8.self)
            bodies.append(body)
            let given = body.split(separator: "&").last!.split(separator: "=").last.map(String.init)!
            if request.url?.path == "/oauth/revoke" {
                valid.remove(given)
                ended.append(given)
                return (Data(), 200)
            }
            guard request.url?.absoluteString == "https://home.example/oauth/token", valid.remove(given) != nil else {
                return (Data(#"{"error":"invalid_grant"}"#.utf8), 400)
            }
            count += 1
            valid.insert("r\(count)")
            return (
                Data(#"{"access_token":"a\#(count)","refresh_token":"r\#(count)","expires_in":900}"#.utf8), 200
            )
        }
    }
}
