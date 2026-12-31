import Foundation
import Testing

@testable import StubeAPI

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

private let uuid = "01903111-1111-7111-8111-111111111111"

/// Answers by path: one host per case, so tests can run at the same time.
private final class Server: URLProtocol, @unchecked Sendable {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        let (status, body): (Int, String) =
            switch url.host {
            case "albums.invalid":
                (
                    200,
                    #"""
                    {"items":[{"id":"stube:photos:album:\#(uuid)","title":"Trips","description":"","count":2,
                    "role":"owner","shared":false,"updated_at":"2026-01-01T00:00:00Z","cover":null,"later":1}],
                    "next_cursor":"more"}
                    """#
                )
            case "added.invalid":
                (201, #"{"id":"\#(uuid)","label":"Milk","checked":false,"revision":1}"#)
            case "changed.invalid":
                (409, #"{"type":"urn:stube:problem:conflict","title":"Conflict","status":409}"#)
            case "removed.invalid": (204, "")
            case "accepted.invalid": (202, #"{"job":"j"}"#)
            case "denied.invalid":
                (403, #"{"type":"urn:stube:problem:forbidden","title":"Forbidden","status":403}"#)
            case "proxy.invalid": (401, "<html>Sign in</html>")
            default: (200, "[]")
            }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: nil)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: Data(body.utf8))
        client?.urlProtocolDidFinishLoading(self)
    }
}

private func client(_ origin: String) throws -> StubeClient {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Server.self]
    return try StubeClient(origin: origin, token: "secret", session: URLSession(configuration: config))
}

private func refusal(
    of origin: String, call: (StubeClient) async throws -> Void = { _ = try await $0.listTracks() }
) async -> StubeResponseError? {
    do {
        try await call(client(origin))
        return nil
    } catch {
        return error as? StubeResponseError
    }
}

@Test func requestsCarryTheTokenAndEscapeTheirValues() throws {
    let request = try client("https://home.example/").listAlbumAssetsRequest(id: uuid, cursor: "a&b+c/d", limit: 20)
    #expect(
        request.url?.absoluteString
            == "https://home.example/api/photos/v1/albums/\(uuid)/assets?cursor=a%26b%2Bc%2Fd&limit=20")
    #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer secret")
    let track = try client("https://home.example:8443").streamTrackRequest(id: "stube:music:track:\(uuid)")
    #expect(
        track.url?.absoluteString
            == "https://home.example:8443/api/music/v1/tracks/stube:music:track:\(uuid)/stream")
}

@Test func anIdCannotLeaveItsPath() throws {
    let api = try client("https://home.example")
    #expect(throws: StubeClientError.path) { try api.getAssetOriginalRequest(id: "..") }
    let request = try api.getAssetOriginalRequest(id: "../admin")
    #expect(request.url?.absoluteString == "https://home.example/api/photos/v1/assets/..%2Fadmin/original")
}

@Test func aBodyIsSentAsJSON() throws {
    let request = try client("https://home.example").batchStatNodesRequest(body: FilesNodeIds(ids: ["a", "b"]))
    #expect(request.httpMethod == "POST")
    #expect(request.value(forHTTPHeaderField: "Content-Type") == "application/json")
    let body = try #require(request.httpBody)
    #expect(try JSONDecoder().decode([String: [String]].self, from: body) == ["ids": ["a", "b"]])
}

@Test(arguments: [
    "http://home.example", "https://user@home.example", "https://home.example/?token=x", "https://home.example/a", "",
])
func otherOriginsAreRefused(origin: String) {
    #expect(throws: StubeClientError.origin) { try client(origin) }
}

@Test func answersAreTyped() async throws {
    let page = try await client("https://albums.invalid").listAlbums(filter: "all")
    #expect(page.nextCursor == "more")
    #expect(page.items.first?.title == "Trips")
    #expect(page.items.first?.cover == nil)
}

@Test func aRefusalKeepsItsStatusAndProblem() async {
    let denied = await refusal(of: "https://denied.invalid")
    #expect(denied?.status == 403)
    #expect(denied?.problem?.type == "urn:stube:problem:forbidden")
}

@Test func aRefusalThatIsNoProblemKeepsItsStatus() async {
    let denied = await refusal(of: "https://proxy.invalid")
    #expect(denied?.status == 401)
    #expect(denied?.problem == nil)
}

@Test func sendsBodyAndKey() async throws {
    let request = try client("https://home.example").setShoppingCheckedRequest(
        id: uuid, body: SetShoppingChecked(checked: true, revision: 7), key: "tick-1")
    #expect(request.httpMethod == "PUT")
    #expect(request.url?.absoluteString == "https://home.example/api/tasks/v1/shopping/\(uuid)/checked")
    #expect(request.value(forHTTPHeaderField: "Content-Type") == "application/json")
    #expect(request.value(forHTTPHeaderField: "Idempotency-Key") == "\"tick-1\"")
    #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer secret")
    struct Sent: Decodable, Equatable {
        let checked: Bool
        let revision: Int64
    }
    let sent = try JSONDecoder().decode(Sent.self, from: #require(request.httpBody))
    #expect(sent == Sent(checked: true, revision: 7))

    // A value that is not given is left out, not sent as null.
    let add = try client("https://home.example").addShoppingItemRequest(
        body: AddShoppingItem(label: "Milk"), key: uuid)
    #expect(try #require(add.httpBody) == Data(#"{"label":"Milk"}"#.utf8))

    let added = try await client("https://added.invalid").addShoppingItem(
        body: AddShoppingItem(label: "Milk", listId: uuid), key: uuid)
    #expect(added.label == "Milk")
}

@Test(arguments: ["", "a\"b", "a b", "ü"])
func aKeyThatNeedsQuotingIsRefused(key: String) throws {
    let api = try client("https://home.example")
    #expect(throws: StubeClientError.key) {
        try api.addShoppingItemRequest(body: AddShoppingItem(label: "Milk"), key: key)
    }
}

@Test func readsProblem() async {
    let refused = await refusal(of: "https://changed.invalid") {
        _ = try await $0.setShoppingChecked(
            id: uuid, body: SetShoppingChecked(checked: true, revision: 1), key: uuid)
    }
    #expect(refused?.status == 409)
    #expect(refused?.problem?.type == "urn:stube:problem:conflict")
}

/// Asks the delegate itself: Foundation on Linux cannot redirect from a `URLProtocol`.
@Test func aRedirectIsNotFollowed() async throws {
    let from = URL(string: "https://home.example")!
    let next = URLRequest(url: URL(string: "https://elsewhere.example")!)
    let response = try #require(HTTPURLResponse(url: from, statusCode: 302, httpVersion: nil, headerFields: nil))
    let followed = await withCheckedContinuation { done in
        NoRedirects().urlSession(
            .shared, task: URLSession.shared.dataTask(with: from), willPerformHTTPRedirection: response,
            newRequest: next, completionHandler: { done.resume(returning: $0) })
    }
    #expect(followed == nil)
}

@Test func aChangeNamesTheVersionItStartedFrom() throws {
    let request = try client("https://home.example").updateNodeRequest(
        id: uuid, body: FilesPatchNode(name: "New.pdf"), key: "k", ifMatch: "\"3\"")
    #expect(request.httpMethod == "PATCH")
    #expect(request.value(forHTTPHeaderField: "If-Match") == "\"3\"")
    #expect(try String(decoding: #require(request.httpBody), as: UTF8.self) == #"{"name":"New.pdf"}"#)
}

@Test func removingExpectsNoAnswer() async throws {
    let request = try client("https://home.example").trashNodeRequest(id: uuid, key: "k")
    #expect(request.httpMethod == "DELETE")
    #expect(request.httpBody == nil)
    #expect(request.value(forHTTPHeaderField: "If-Match") == nil)
    try await client("https://removed.invalid").trashNode(id: uuid, key: "k")
    try await client("https://accepted.invalid").deleteTrashNode(id: uuid, key: "k")
    let refusal = await refusal(of: "https://denied.invalid") { try await $0.trashNode(id: uuid, key: "k") }
    #expect(refusal?.status == 403)
}

/// The server takes a key again only with the same bytes.
@Test func aRepeatSendsTheSameBytes() throws {
    let api = try client("https://home.example")
    let bodies = try (0..<20).map { _ in
        try api.createFileRequest(
            body: FilesNewFile(blob: "b", name: "n", onConflict: "fail", parent: "p", skipSame: true), key: "k"
        ).httpBody
    }
    #expect(Set(bodies).count == 1)
    #expect(
        try String(decoding: #require(bodies[0]), as: UTF8.self).hasPrefix(#"{"blob":"b","name":"n","on_conflict""#))
}
