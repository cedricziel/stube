import Foundation
import StubeAPI
import Testing

@testable import StubeFiles

private let home = FakeServer.Space(id: "home")

private func server(_ preview: FakeServer.Preview) -> FakeServer {
    var node = FakeServer.Node(id: file("a"), name: "a.jpg", parent: home.root, space: home.id)
    node.preview = preview
    return FakeServer(spaces: [home], nodes: [node])
}

private func place(_ server: FakeServer) -> FilesPlace {
    FilesPlace(
        homeName: "Home", client: { try server.client(token: $0 ? "fresh" : "secret") },
        fetch: { _, request, _ in try server.download(request) }, wait: .zero)
}

private func size(_ preview: Data?) throws -> String? {
    try preview.map { try JSONDecoder().decode([String: String].self, from: $0) }?["preview"]
}

@Test func previewsComeFromTheServer() async throws {
    let place = place(server(.ready))
    #expect(try await size(place.preview(of: file("a"), pixels: 512)) == "small")
    #expect(try await size(place.preview(of: file("a"), pixels: 513)) == "large")
}

@Test func noPreviewIsNoError() async throws {
    #expect(try await place(server(.none)).preview(of: file("a"), pixels: 100) == nil)
}

@Test func foldersAreNotAskedFor() async throws {
    let server = server(.ready)
    #expect(try await place(server).preview(of: home.root, pixels: 100) == nil)
    #expect(server.requests.isEmpty)
}

/// Not the same as a file without one: the system would never ask again.
@Test func aPreviewOfAFileThatMayNotBeViewedIsAnError() async throws {
    await #expect(throws: PlaceError.gone) { try await place(server(.ready)).preview(of: file("b"), pixels: 100) }
}

@Test func waitsForAPreviewThatIsBeingMade() async throws {
    #expect(try await size(place(server(.making(2))).preview(of: file("a"), pixels: 100)) == "small")
}

@Test func givesUpOnAPreviewThatTakesTooLong() async throws {
    let server = server(.making(100))
    await #expect(throws: StubeResponseError.self) { try await place(server).preview(of: file("a"), pixels: 100) }
    #expect(server.requests.count == 5)
}

@Test func aPreviewRenewsTheSignIn() async throws {
    let server = server(.ready)
    server.accept(["fresh"])
    #expect(try await size(place(server).preview(of: file("a"), pixels: 100)) == "small")
    server.accept([])
    await #expect(throws: SignInError.ended) { try await place(server).preview(of: file("a"), pixels: 100) }
}
