import Foundation

@testable import StubeAPI

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

/// A Files server in memory, reached under a host of its own, so tests can run at the same time.
final class FakeServer: @unchecked Sendable {
    struct Node {
        var id: String
        var name: String
        var parent: String?
        var space: String
        var origin = "managed"
        var version = 1
        var content = 7
        var blob: String?
        var preview = Preview.ready
    }

    enum Preview {
        case ready, none
        /// How often the server answers that it still makes it.
        case making(Int)
    }

    struct Reply {
        var status: Int
        var body: Any?
        var headers: [String: String] = [:]
    }

    /// What goes wrong once, with the first request it applies to.
    struct Fault {
        /// Such as `PATCH uploads/`.
        var request: String
        /// How many of these requests pass before.
        var after = 0
        /// Whether the server still does what was asked.
        var arrives: Bool
    }

    struct Changes {
        var created: [String] = []
        var updated: [String] = []
        var destroyed: [String] = []
        var newState: String
        var hasMore = false
    }

    struct Space {
        var id: String
        var name: String?
        var canEdit = true
        var state = "s1"
        /// By the state the client holds. No entry answers 410.
        var changes: [String: Changes] = [:]
        var root: String { folder("root-\(id)") }
    }

    private let lock = NSLock()
    private let host = "\(UUID().uuidString.lowercased()).invalid"
    var spaces: [Space] = []
    var nodes: [Node] = []
    var uploads: [Upload] = []
    var expired: Set<String> = []
    /// The newest first.
    var trash: [Node] = []
    var trashed: [String] { trash.map(\.id) }
    /// What each `Idempotency-Key` was answered with.
    var replies: [String: (request: Data, reply: Reply)] = [:]
    private var faults: [Fault] = []
    private var seen: [String] = []
    private var race: ((inout [Node]) -> Void)?
    private var tokens: Set<String> = ["secret"]

    init(spaces: [Space], nodes: [Node] = []) {
        self.spaces = spaces
        self.nodes = nodes
        Router.lock.withLock { Router.servers[host] = self }
    }

    deinit { Router.lock.withLock { Router.servers[host] = nil } }

    var requests: [String] { lock.withLock { seen } }

    func change(_ edit: (inout [Space], inout [Node]) -> Void) {
        lock.withLock { edit(&spaces, &nodes) }
    }

    /// Downloads without a session.
    func download(_ request: URLRequest) throws -> URL {
        let (status, body) = answer(request)
        guard status == 200 else {
            let problem = try? JSONDecoder().decode(
                StubeProblem.self, from: JSONSerialization.data(withJSONObject: body))
            throw StubeResponseError(status: status, problem: problem)
        }
        let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try JSONSerialization.data(withJSONObject: body).write(to: file)
        return file
    }

    /// Changes the files just before the next download is answered.
    func raceNextDownload(_ edit: @escaping (inout [Node]) -> Void) { lock.withLock { race = edit } }

    func accept(_ tokens: Set<String>) { lock.withLock { self.tokens = tokens } }

    func client(token: String = "secret") throws -> StubeClient {
        let config = URLSessionConfiguration.ephemeral
        config.protocolClasses = [Router.self]
        return try StubeClient(origin: "https://\(host)", token: token, session: URLSession(configuration: config))
    }

    func fail(_ fault: Fault) { lock.withLock { faults.append(fault) } }

    /// Nil when the connection drops.
    fileprivate func reply(to request: URLRequest) -> Reply? {
        let path = request.url!.path.split(separator: "/").drop { $0 != "uploads" && $0 != "v1" }
        let name = "\(request.httpMethod!) \((path.first == "v1" ? path.dropFirst() : path).joined(separator: "/"))"
        let fault: Fault? = lock.withLock {
            guard let index = faults.firstIndex(where: { name.hasPrefix($0.request) }) else { return nil }
            faults[index].after -= 1
            return faults[index].after < 0 ? faults.remove(at: index) : nil
        }
        if fault?.arrives == false { return nil }
        let reply =
            lock.withLock { change(request, name: name) }
            ?? { () -> Reply in
                let (status, body) = answer(request)
                return Reply(status: status, body: body)
            }()
        return fault == nil ? reply : nil
    }

    func allows(_ request: URLRequest) -> Bool {
        tokens.contains(String(request.value(forHTTPHeaderField: "Authorization")?.dropFirst("Bearer ".count) ?? ""))
    }

    func note(_ request: String) { seen.append(request) }

    fileprivate func answer(_ request: URLRequest) -> (Int, Any) {
        lock.withLock {
            guard let token = request.value(forHTTPHeaderField: "Authorization")?.dropFirst("Bearer ".count),
                tokens.contains(String(token))
            else { return problem(401, "unauthenticated") }
            let url = URLComponents(url: request.url!, resolvingAgainstBaseURL: false)!
            let query = Dictionary(uniqueKeysWithValues: (url.queryItems ?? []).map { ($0.name, $0.value ?? "") })
            let path = url.path.split(separator: "/").dropFirst(3).map(String.init)
            seen.append(path.joined(separator: "/"))
            switch (path.first, path.last) {
            case ("spaces", "spaces"): return (200, ["items": spaces.map(json)])
            case ("spaces", "changes"):
                guard let space = spaces.first(where: { $0.id == path[1] }) else { return problem(404, "not-found") }
                let since = String(query["since"]!.prefix { $0 != "~" })
                let quiet = since == space.state ? Changes(newState: since) : nil
                guard let changes = space.changes[since] ?? quiet else {
                    return problem(410, "cannot-calculate-changes")
                }
                return (
                    200,
                    [
                        "created": changes.created, "updated": changes.updated, "destroyed": changes.destroyed,
                        "new_state": sealed(changes.newState), "has_more": changes.hasMore,
                    ]
                )
            case ("spaces", "trash"):
                guard spaces.contains(where: { $0.id == path[1] }) else { return problem(404, "not-found") }
                return (200, page(of: trash.filter { $0.space == path[1] }, from: query["cursor"], json: trashJson))
            case ("folders", "children"):
                let id = folder(path[1])
                guard nodes.contains(where: { $0.parent == id }) || spaces.contains(where: { $0.root == id }) else {
                    return problem(404, "not-found")
                }
                let children = nodes.filter { $0.parent == id }
                return (200, page(of: children, from: query["cursor"], json: json).merging(["state": "s1"]) { $1 })
            case ("files", "content"):
                guard let node = nodes.first(where: { $0.id == file(path[1]) }) else {
                    return problem(404, "not-found")
                }
                if let race { race(&nodes) }
                race = nil
                let content = nodes.first { $0.id == node.id }!.content
                guard request.value(forHTTPHeaderField: "If-Match") == "\"\(content)\"" else {
                    return problem(412, "precondition-failed")
                }
                return (200, ["bytes of version": content])
            case ("files", "thumbnail"):
                guard let index = nodes.firstIndex(where: { $0.id == file(path[1]) }) else {
                    return problem(404, "not-found")
                }
                switch nodes[index].preview {
                case .none: return problem(404, "files:no-preview")
                case .making(let left) where left > 0:
                    nodes[index].preview = .making(left - 1)
                    return (202, [String]())
                default: return (200, ["preview": query["size"] ?? "small"])
                }
            case ("nodes", "stat"):
                let ids = (try? JSONDecoder().decode([String: [String]].self, from: body(of: request)))?["ids"] ?? []
                guard ids.count <= 100 else { return problem(400, "validation") }
                let found = nodes.filter { ids.contains($0.id) }
                return (
                    200,
                    [
                        "items": found.map(json),
                        "not_found": ids.filter { id in !found.contains { $0.id == id } },
                    ]
                )
            default: return problem(404, "not-found")
            }
        }
    }

    private func page(of nodes: [Node], from cursor: String?, json: (Node) -> [String: Any]) -> [String: Any] {
        let start = Int(cursor ?? "0")!
        let end = min(start + 2, nodes.count)
        return ["items": nodes[start..<end].map(json), "next_cursor": end < nodes.count ? "\(end)" : NSNull()]
    }

    private func trashJson(_ node: Node) -> [String: Any] {
        json(node).merging([
            "original_path": "", "original_ancestor_ids": [String](), "trashed_at": "2026-01-02T03:04:05Z",
            "trashed_by": NSNull(), "purge_at": "2026-02-02T03:04:05Z",
        ]) { $1 }
    }

    /// Reads differently every time, as the state of a real server does.
    private func sealed(_ state: String) -> String { "\(state)~\(UUID().uuidString)" }

    private func json(_ space: Space) -> [String: Any] {
        [
            "id": space.id, "kind": space.name == nil ? "home" : "shared", "name": space.name ?? NSNull(),
            "root": space.root, "state": sealed(space.state), "can_edit": space.canEdit,
        ]
    }

    func json(_ node: Node) -> [String: Any] {
        let isFile = node.id.contains(":file:")
        return [
            "id": node.id, "kind": isFile ? "file" : "folder", "space": node.space, "parent": node.parent ?? NSNull(),
            "name": node.name, "size": isFile ? 5 : NSNull(), "media_type": NSNull(),
            "created_at": "2026-01-02T03:04:05Z", "modified_at": "2026-01-02T03:04:05.678901Z",
            "modified_by": NSNull(), "version": node.version, "content_version": node.content, "origin": node.origin,
            "blake3": node.blob ?? NSNull(), "available": true,
        ]
    }

    func problem(_ status: Int, _ type: String) -> (Int, Any) {
        (status, ["type": "urn:stube:problem:\(type)", "title": type, "status": status])
    }
}

func folder(_ name: String) -> String { "stube:files:folder:\(name)" }
func file(_ name: String) -> String { "stube:files:file:\(name)" }

/// Apple's Foundation hands a protocol the body as a stream.
func body(of request: URLRequest) -> Data {
    if let body = request.httpBody { return body }
    guard let stream = request.httpBodyStream else { return Data() }
    stream.open()
    defer { stream.close() }
    var data = Data()
    var buffer = [UInt8](repeating: 0, count: 4096)
    while case let count = stream.read(&buffer, maxLength: buffer.count), count > 0 {
        data.append(contentsOf: buffer[..<count])
    }
    return data
}

private final class Router: URLProtocol, @unchecked Sendable {
    static let lock = NSLock()
    nonisolated(unsafe) static var servers: [String: FakeServer] = [:]

    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        let server = Self.lock.withLock { Self.servers[url.host!] }
        guard let reply = server?.reply(to: request) else {
            client?.urlProtocol(self, didFailWithError: URLError(.networkConnectionLost))
            return
        }
        let response = HTTPURLResponse(
            url: url, statusCode: reply.status, httpVersion: nil, headerFields: reply.headers)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        if let body = reply.body {
            client?.urlProtocol(self, didLoad: try! JSONSerialization.data(withJSONObject: body))
        }
        client?.urlProtocolDidFinishLoading(self)
    }
}
