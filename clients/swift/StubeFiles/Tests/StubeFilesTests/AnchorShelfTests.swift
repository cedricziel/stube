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

/// The IDs of an account and a household are long, and a folder name holds at most 255 bytes.
private let longOwner = PlaceOwner(
    account: "stube:core:account:" + String(repeating: "a", count: 90),
    household: "stube:core:household:" + UUID().uuidString)

@Test func aPlaceWithLongIDsRemembersWhereItWas() async throws {
    #expect(longOwner.identifier.utf8.count > 255)
    let base = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let shelf = AnchorShelf(directory: placeFolder(longOwner.identifier, in: base))
    let current = try await anchor(["a"])
    #expect(try shelf.anchor(for: shelf.token(for: current)) == current)
}

@Test func aPlaceWithLongIDsRemembersWhatItKeeps() throws {
    let base = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let kept = KeptItems(file: placeFolder(longOwner.identifier, in: base))
    try kept.save(["one"])
    #expect(kept.ids == ["one"])
}

@Test func twoPlacesNeverShareAFolder() {
    let base = FileManager.default.temporaryDirectory
    let other = PlaceOwner(account: longOwner.account, household: "stube:core:household:" + UUID().uuidString)
    #expect(placeFolder(longOwner.identifier, in: base) != placeFolder(other.identifier, in: base))
    // As earlier builds named it, so a place with short IDs keeps what it has.
    #expect(placeFolder("61.62", in: base) == base.appendingPathComponent("61.62"))
}

/// The system lists again at once when an anchor expired. Without a new one to give it, it would
/// do so without end.
@Test func anAnchorOnlyExpiresWhenThereIsANewOne() async throws {
    let server = FakeServer(spaces: [FakeServer.Space(id: "space", state: "a")])
    let place = FilesPlace(homeName: "Home") { _ in try server.client() }
    await #expect(throws: PlaceError.expired) { try await shelf().anchor(for: Data(), in: place) }

    let offline = FilesPlace(homeName: "Home") { _ in throw URLError(.notConnectedToInternet) }
    await #expect(throws: URLError.self) { try await shelf().anchor(for: Data(), in: offline) }

    let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try Data().write(to: file)
    let unwritable = AnchorShelf(directory: file.appendingPathComponent("anchors"))
    await #expect(throws: CocoaError.self) { try await unwritable.anchor(for: Data(), in: place) }
}
