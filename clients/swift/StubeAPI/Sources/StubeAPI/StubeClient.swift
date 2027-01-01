import Foundation

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

/// Calls a Stube server with a bearer token.
///
/// Every operation has a `…Request` function, for downloads the app runs itself. Operations that
/// answer JSON also have a function that sends it. The caller owns the session.
///
/// A change needs a `key`: sending it again with the same key does not repeat it. Nothing is sent
/// again by itself.
public struct StubeClient: Sendable {
    private let origin: String
    private let token: String
    private let session: URLSession

    /// Throws `StubeClientError.origin` unless `origin` is an HTTPS address without a path.
    public init(origin: String, token: String, session: URLSession) throws {
        self.origin = try Self.checked(origin)
        self.token = token
        self.session = session
    }

    /// A form to send to the token endpoint of `origin`, or to the one that ends a token, still
    /// without a body and without a bearer token. Throws `StubeClientError.origin` as `init` does.
    public static func tokenRequest(origin: String, revoking: Bool = false) throws -> URLRequest {
        guard let url = URL(string: try checked(origin) + (revoking ? "/oauth/revoke" : "/oauth/token"))
        else { throw StubeClientError.origin }
        var request = URLRequest(url: url)
        request.httpMethod = "POST"
        request.httpShouldHandleCookies = false
        request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
        return request
    }

    private static func checked(_ origin: String) throws -> String {
        guard let url = strictURL(origin),
            url.scheme == "https", let host = url.host, !host.isEmpty,
            url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
            ["", "/"].contains(url.path)
        else { throw StubeClientError.origin }
        return origin.hasSuffix("/") ? String(origin.dropLast()) : origin
    }

    private static func strictURL(_ text: String) -> URL? {
        #if os(macOS)
            // Before macOS 14 this initializer refuses invalid characters itself.
            guard #available(macOS 14, *) else { return URL(string: text) }
        #endif
        return URL(string: text, encodingInvalidCharacters: false)
    }

    func request(_ path: [String], query: [(String, String?)]) throws -> URLRequest {
        guard !path.contains(where: { ["", ".", ".."].contains($0) }) else { throw StubeClientError.path }
        var address = origin
        for segment in path { address += try "/" + Self.encode(segment, keeping: ":") }
        let given = try query.compactMap { name, value in
            try value.map { try "\(Self.encode(name))=\(Self.encode($0))" }
        }
        if !given.isEmpty { address += "?" + given.joined(separator: "&") }
        guard let url = URL(string: address) else { throw StubeClientError.path }
        var request = URLRequest(url: url)
        request.httpShouldHandleCookies = false
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return request
    }

    /// Sends `request` and stores the answer in a file, which then belongs to the caller.
    /// `started` gets the task, to follow or cancel it.
    /// From macOS 13, because before that the system does not say when the task starts.
    @available(macOS 13, *)
    public func download(
        _ request: URLRequest, started: @escaping @Sendable (URLSessionTask) -> Void = { _ in }
    ) async throws -> URL {
        let (file, response) = try await session.download(for: request, delegate: NoRedirects(started: started))
        guard let http = response as? HTTPURLResponse, http.statusCode == 200 else {
            defer { try? FileManager.default.removeItem(at: file) }
            guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
            let problem = try? JSONDecoder().decode(StubeProblem.self, from: Data(contentsOf: file))
            throw StubeResponseError(status: http.statusCode, problem: problem)
        }
        return file
    }

    /// Escapes all but unreserved characters: a server reads a bare `+` in a query as a space.
    private static func encode(_ text: String, keeping kept: String = "") throws -> String {
        let allowed = unreserved.union(CharacterSet(charactersIn: kept))
        guard let encoded = text.addingPercentEncoding(withAllowedCharacters: allowed) else {
            throw StubeClientError.path
        }
        return encoded
    }

    func send<Answer: Decodable>(_ request: URLRequest) async throws -> Answer {
        try JSONDecoder().decode(Answer.self, from: await answer(to: request, among: [200, 201]).0)
    }

    /// The server may finish later what it accepted.
    func sendExpectingNothing(_ request: URLRequest) async throws {
        _ = try await answer(to: request, among: [202, 204])
    }

    func answer(to request: URLRequest, among expected: Set<Int>) async throws -> (Data, HTTPURLResponse) {
        let (data, response) = try await session.data(for: request, delegate: NoRedirects())
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse else { throw URLError(.badServerResponse) }
        guard expected.contains(http.statusCode) else {
            throw StubeResponseError(
                status: http.statusCode, problem: try? JSONDecoder().decode(StubeProblem.self, from: data))
        }
        return (data, http)
    }
}

extension URLRequest {
    /// This request as a change that sends `body` as JSON. `key` is made of letters, digits, `-`,
    /// `.`, `_` and `~`, as a UUID is, so it needs no escapes in the header. With `ifMatch` the
    /// server refuses the change unless the object still has that `ETag`.
    func write(_ method: String, body: some Encodable, key: String, ifMatch: String? = nil) throws -> URLRequest {
        try write(method, body: body).write(method, key: key, ifMatch: ifMatch)
    }

    /// This request as a change without a body.
    func write(_ method: String, key: String, ifMatch: String? = nil) throws -> URLRequest {
        guard !key.isEmpty, key.utf8.count <= 255, key.unicodeScalars.allSatisfy(unreserved.contains) else {
            throw StubeClientError.key
        }
        var request = self
        request.httpMethod = method
        request.setValue("\"\(key)\"", forHTTPHeaderField: "Idempotency-Key")
        request.setValue(ifMatch, forHTTPHeaderField: "If-Match")
        return request
    }

    /// This request as a question that sends `body` as JSON.
    func write(_ method: String, body: some Encodable) throws -> URLRequest {
        var request = self
        request.httpMethod = method
        let encoder = JSONEncoder()
        // Otherwise the order changes, and the server refuses a repeat with the same key.
        encoder.outputFormatting = .sortedKeys
        request.httpBody = try encoder.encode(body)
        request.setValue("application/json", forHTTPHeaderField: "Content-Type")
        return request
    }
}

/// The characters that need no escape in an address (RFC 3986).
private let unreserved = CharacterSet(
    charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~")

/// A redirect could carry the token to another server. Foundation on Linux (Swift 6.0) ignores this
/// delegate, so there the session has to refuse redirects itself.
public final class NoRedirects: NSObject, URLSessionTaskDelegate {
    private let started: @Sendable (URLSessionTask) -> Void

    public init(started: @escaping @Sendable (URLSessionTask) -> Void = { _ in }) { self.started = started }

    public func urlSession(_ session: URLSession, didCreateTask task: URLSessionTask) { started(task) }

    public func urlSession(
        _ session: URLSession, task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
        completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}

public enum StubeClientError: Error { case origin, path, key }

/// The server answered with something other than success.
public struct StubeResponseError: Error {
    public let status: Int
    /// Absent when the body is no problem document.
    public let problem: StubeProblem?

    /// For a caller that sends a `…Request` itself.
    public init(status: Int, problem: StubeProblem? = nil) {
        self.status = status
        self.problem = problem
    }
}

/// An RFC 9457 problem document.
public struct StubeProblem: Decodable, Sendable {
    public let type: String
    public let title: String
    public let detail: String?
    /// The global ID of the file or folder that has the name already.
    public let existing: String?
}
