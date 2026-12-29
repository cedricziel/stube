import Foundation

enum MediaError: Error { case invalid, denied, unavailable }

struct Page: Decodable {
    let items: [Entry]
    let nextCursor: String?
    enum CodingKeys: String, CodingKey {
        case items
        case nextCursor = "next_cursor"
    }
}

struct Entry: Decodable, Identifiable {
    struct Artist: Decodable { let name: String }
    let id: String
    let title, cover, kind, takenLocal: String?
    enum CodingKeys: String, CodingKey {
        case id, title, cover, kind, artists
        case takenLocal = "taken_local"
    }
    let artists: [Artist]?
}

enum Route: Hashable {
    case albums
    case contents(String)
    case tracks
    case preview(String)
    case thumb(String)
    case video(String)
    case track(String)
}

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
    func urlSession(
        _ session: URLSession, task: URLSessionTask,
        willPerformHTTPRedirection response: HTTPURLResponse,
        newRequest request: URLRequest,
        completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}

final class Media: Sendable {
    private let origin: URL
    private let token: String
    private let session: URLSession

    init(server: String, token: String, config: URLSessionConfiguration = .ephemeral) throws {
        guard let url = URL(string: server, encodingInvalidCharacters: false),
            url.scheme == "https", url.host?.isEmpty == false,
            url.user == nil, url.password == nil, url.query == nil, url.fragment == nil,
            ["", "/"].contains(url.path), token.hasPrefix("stube_pat_"),
            !token.contains(where: { $0.isWhitespace || $0.isNewline })
        else { throw MediaError.invalid }
        origin = url
        self.token = token
        config.urlCache = nil
        config.httpCookieStorage = nil
        config.urlCredentialStorage = nil
        session = URLSession(configuration: config, delegate: NoRedirect(), delegateQueue: nil)
    }

    func close() { session.invalidateAndCancel() }

    func request(_ route: Route, cursor: String? = nil) throws -> URLRequest {
        func local(_ id: String, _ prefix: String) throws -> String {
            let suffix = String(id.dropFirst(prefix.count))
            guard id.hasPrefix(prefix), UUID(uuidString: suffix) != nil else { throw MediaError.invalid }
            return suffix
        }
        let path: String
        var query: [URLQueryItem] = []
        switch route {
        case .albums:
            path = "photos/v1/albums"
            query.append(.init(name: "filter", value: "all"))
        case .contents(let id):
            path = try "photos/v1/albums/\(local(id, "stube:photos:album:"))/assets"
        case .tracks:
            path = "music/v1/tracks"
            query.append(.init(name: "sort", value: "title"))
        case .track(let id):
            _ = try local(id, "stube:music:track:")
            path = "music/v1/tracks/\(id)/stream"
        case .thumb(let id), .preview(let id), .video(let id):
            let asset = try local(id, "stube:photos:asset:")
            let variant =
                route == .video(id) ? "original" : route == .thumb(id) ? "thumbnail/thumb" : "thumbnail/preview"
            path = "photos/v1/assets/\(asset)/\(variant)"
        }
        if let cursor { query.append(.init(name: "cursor", value: cursor)) }
        var url = origin.appending(path: "api/\(path)")
        if !query.isEmpty { url.append(queryItems: query) }
        var request = URLRequest(url: url)
        request.setValue("Bearer \(token)", forHTTPHeaderField: "Authorization")
        return request
    }

    static func validate(_ status: Int, ranged: Bool) throws {
        if status == 401 || status == 403 { throw MediaError.denied }
        guard status == (ranged ? 206 : 200) else { throw MediaError.unavailable }
    }

    static func total(_ header: String, offset: Int64, count: Int) throws -> Int64 {
        let (end, overflow) = offset.addingReportingOverflow(Int64(count))
        let prefix = "bytes \(offset)-\(end &- 1)/"
        guard !overflow, count > 0, header.hasPrefix(prefix),
            let size = Int64(header.dropFirst(prefix.count)), size >= end
        else { throw MediaError.unavailable }
        return size
    }

    func read(_ route: Route, cursor: String? = nil, range: Range<Int64>? = nil) async throws -> (
        Data, HTTPURLResponse
    ) {
        var request = try request(route, cursor: cursor)
        if let range {
            request.setValue("bytes=\(range.lowerBound)-\(range.upperBound - 1)", forHTTPHeaderField: "Range")
        }
        let (data, response) = try await session.data(for: request)
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse else { throw MediaError.unavailable }
        try Self.validate(http.statusCode, ranged: range != nil)
        return (data, http)
    }
}
