import Foundation
import StubeAPI

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

public enum SignInError: Error, Equatable {
    /// The member has to turn the place on again in Hub.
    case ended
    /// The code was used before or is older than a minute.
    case codeRefused
    /// The server answered something else than a token.
    case server(status: Int)
}

/// What the device keeps of a sign-in.
public struct StoredSignIn: Codable, Sendable, Equatable {
    public let server: String
    public let refreshToken: String
}

/// Where Hub leaves the sign-in for the extension.
public protocol SignInStore: Sendable {
    func read() throws -> StoredSignIn?
    /// Nil deletes it.
    func save(_ signIn: StoredSignIn?) throws
}

/// The place's own sign-in, which reaches files only. Hub redeems a code into it, and from
/// then on only the extension renews it: a refresh token works once, and two processes using
/// the same one count as theft.
public actor SignIn {
    private struct Access {
        let server: String
        let token: String
        let expires: Date
    }

    private struct Answer: Decodable {
        let accessToken: String
        let refreshToken: String
        let expiresIn: Double
    }

    private struct Refusal: Decodable { let error: String }

    private static let clientID = "stube-files-provider"
    /// Renews this long before the end, so that a token outlives its request.
    private static let margin: TimeInterval = 60

    private let store: any SignInStore
    private let now: @Sendable () -> Date
    private let send: @Sendable (URLRequest) async throws -> (Data, Int)
    private var access: Access?
    private var renewal: Task<Access, any Error>?
    /// A new refresh token that could not be stored yet.
    private var unsaved: StoredSignIn?

    public init(store: any SignInStore) {
        let config = URLSessionConfiguration.ephemeral
        config.urlCache = nil
        let session = URLSession(configuration: config)
        self.init(store: store) { request in
            let (data, response) = try await session.data(for: request, delegate: NoRedirects())
            guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
            return (data, http.statusCode)
        }
    }

    init(
        store: any SignInStore, now: @escaping @Sendable () -> Date = { Date() },
        send: @escaping @Sendable (URLRequest) async throws -> (Data, Int)
    ) {
        self.store = store
        self.now = now
        self.send = send
    }

    /// Exchanges the code Hub asked for. The sign-in stored before stays when that fails.
    public func redeem(_ code: String, server: String) async throws {
        do {
            let (stored, _) = try await ask(
                server, grant: "urn:ietf:params:oauth:grant-type:device_code", field: "device_code", code)
            try store.save(stored)
        } catch SignInError.ended {
            throw SignInError.codeRefused
        }
    }

    /// The address of the server, while somebody is signed in.
    func server() throws -> String? { try store.read()?.server }

    public func isSignedIn() throws -> Bool { try store.read() != nil }

    /// Forgets the sign-in, then asks the server to end it. Without the server it still ends
    /// here, and the member can end it under their sign-ins.
    public func end() async throws {
        access = nil
        unsaved = nil
        guard let stored = try store.read() else { return }
        try store.save(nil)
        var request = try StubeClient.tokenRequest(origin: stored.server, revoking: true)
        request.timeoutInterval = 10
        request.httpBody = Self.form([("client_id", Self.clientID), ("token", stored.refreshToken)])
        _ = try? await send(request)
    }

    /// A client with a working token. Ask for a `fresh` one when the server refused the last.
    public func client(fresh: Bool = false) async throws -> StubeClient {
        let access = try await current(fresh: fresh)
        return try StubeClient(origin: access.server, token: access.token, session: Self.session)
    }

    private static let session = URLSession(configuration: .ephemeral)

    private func current(fresh: Bool) async throws -> Access {
        if let renewal { return try await renewal.value }
        if !fresh, unsaved == nil, let access, access.expires > now().addingTimeInterval(Self.margin) { return access }
        let renewal = Task { try await renew() }
        self.renewal = renewal
        defer { self.renewal = nil }
        return try await renewal.value
    }

    private func renew() async throws -> Access {
        access = nil
        let held = try store.read()
        guard let stored = unsaved ?? held else { throw SignInError.ended }
        do {
            let (next, access) = try await ask(
                stored.server, grant: "refresh_token", field: "refresh_token", stored.refreshToken)
            // Hub ended or replaced the sign-in in the meantime, which must stay so.
            guard try store.read() == held else { return try await renew() }
            unsaved = next
            try store.save(next)
            unsaved = nil
            self.access = access
            return access
        } catch SignInError.ended {
            unsaved = nil
            // Hub may have stored a new sign-in in the meantime.
            if try store.read() == stored { try store.save(nil) }
            throw SignInError.ended
        }
    }

    private func ask(
        _ server: String, grant: String, field: String, _ secret: String
    ) async throws -> (StoredSignIn, Access) {
        var request = try StubeClient.tokenRequest(origin: server)
        let fields = [("grant_type", grant), ("client_id", Self.clientID), (field, secret)]
        request.httpBody = Self.form(fields)
        let (data, status) = try await send(request)
        guard status == 200 else {
            if status == 400, (try? JSONDecoder().decode(Refusal.self, from: data))?.error == "invalid_grant" {
                throw SignInError.ended
            }
            throw SignInError.server(status: status)
        }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let answer = try decoder.decode(Answer.self, from: data)
        return (
            StoredSignIn(server: server, refreshToken: answer.refreshToken),
            Access(
                server: server, token: answer.accessToken, expires: now().addingTimeInterval(answer.expiresIn))
        )
    }

    private static func form(_ fields: [(String, String)]) -> Data {
        Data(fields.map { "\($0)=\(escape($1))" }.joined(separator: "&").utf8)
    }

    private static func escape(_ text: String) -> String {
        text.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? ""
    }
}
