import Foundation
import StubeAPI
import Testing

@testable import StubeFiles

private func shelf() -> AnchorShelf {
    AnchorShelf(directory: FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString))
}

private func anchor(_ states: [String]) async throws -> PlaceAnchor {
    let spaces = states.enumerated().map { FakeServer.Space(id: "space-\($0.offset)", state: $0.element) }
    let server = FakeServer(spaces: spaces)
    return try await FilesPlace(homeName: "Home") { _ in try server.client() }.anchor()
}

/// The system treats an anchor of more than 500 bytes as expired.
@Test func aTokenStaysShortWithManySpaces() async throws {
    let shelf = shelf()
    let many = try await anchor((0..<100).map { "state-\($0)" })
    #expect(many.data.count > 500)
    let token = try shelf.token(for: many)
    #expect(token.count < 100)
    #expect(shelf.anchor(for: token) == many)
}

@Test func anUnchangedAnchorKeepsItsToken() async throws {
    let shelf = shelf()
    let same = try await anchor(["a"])
    let first = try shelf.token(for: same)
    #expect(try shelf.token(for: same) == first)
    #expect(try await shelf.token(for: anchor(["b"])) != first)
}

@Test func onlyTheLatestAreKept() async throws {
    let shelf = shelf()
    let oldest = try await shelf.token(for: anchor(["0"]))
    var last = oldest
    for state in 1...AnchorShelf.kept { last = try await shelf.token(for: anchor(["\(state)"])) }
    #expect(shelf.anchor(for: oldest) == nil)
    #expect(shelf.anchor(for: last) != nil)
}

@Test func aTokenCannotNameAnotherFile() {
    for text in ["", "../secret", "/etc/passwd", UUID().uuidString] {
        #expect(shelf().anchor(for: Data(text.utf8)) == nil)
    }
}
