import Foundation
import Testing

@testable import StubeFiles

private let home = FakeServer.Space(id: "home")
private let shared = FakeServer.Space(id: "shared", name: "Papers", canEdit: false)

private func place(_ server: FakeServer) -> FilesPlace {
    FilesPlace(homeName: "Home") { _ in try server.client() }
}

private func names(_ items: [PlaceItem]) -> [String] { items.map(\.name) }

private func node(_ id: String, in space: FakeServer.Space, name: String? = nil) -> FakeServer.Node {
    .init(id: id, name: name ?? id, parent: space.root, space: space.id)
}

@Test func spacesAreTheTopLevel() async throws {
    let items = try await place(FakeServer(spaces: [home, shared])).topLevel()
    #expect(names(items) == ["Home", "Papers"])
    #expect(items.map(\.id) == [home.root, shared.root])
    #expect(items.allSatisfy { $0.parent == nil && $0.isSpace && $0.kind == .folder })
}

@Test func aSpaceIsTheSameItemWhenAskedAlone() async throws {
    let root = FakeServer.Node(id: shared.root, name: "Papers", space: shared.id)
    let place = place(FakeServer(spaces: [home, shared], nodes: [root]))
    #expect(try await place.item(shared.root) == place.topLevel()[1])
}

@Test func viewerItemsAreReadOnly() async throws {
    let server = FakeServer(spaces: [home, shared], nodes: [node(file("a"), in: home), node(file("b"), in: shared)])
    let place = place(server)
    #expect(try await place.item(file("a")).canEdit)
    #expect(try await !place.item(file("b")).canEdit)
    #expect(try await !place.children(of: shared.root, after: nil).items[0].canEdit)
}

@Test func anItemCarriesWhatFilesShows() async throws {
    let place = place(FakeServer(spaces: [home], nodes: [node(file("a"), in: home, name: "Letter.pdf")]))
    let item = try await place.item(file("a"))
    #expect(item.name == "Letter.pdf")
    #expect(item.kind == .file)
    #expect(item.size == 5)
    #expect(item.contentVersion == 7)
    #expect(item.version == 1)
    #expect(item.created == Date(timeIntervalSince1970: 1_767_323_045))
    #expect(try abs(#require(item.modified).timeIntervalSince1970 - 1_767_323_045.678) < 0.01)
}

@Test func mountedFilesAreLeftOut() async throws {
    var mounted = node(file("nas"), in: home)
    mounted.origin = "external"
    let place = place(FakeServer(spaces: [home], nodes: [mounted, node(file("a"), in: home)]))
    #expect(try await place.children(of: home.root, after: nil).items.map(\.id) == [file("a")])
    await #expect(throws: PlaceError.gone) { try await place.item(file("nas")) }
}

@Test func pagesUntilTheEnd() async throws {
    let place = place(FakeServer(spaces: [home], nodes: (1...5).map { node(file("\($0)"), in: home) }))
    var found: [String] = []
    var cursor: String?
    repeat {
        let page = try await place.children(of: home.root, after: cursor)
        found += names(page.items)
        cursor = page.next
    } while cursor != nil
    #expect(found == (1...5).map { file("\($0)") })
}

/// Follows `place` from `anchor` until nothing more comes.
private func follow(_ place: FilesPlace, from anchor: PlaceAnchor) async throws -> (
    updated: Set<String>, deleted: Set<String>, anchor: PlaceAnchor
) {
    var updated: Set<String> = []
    var deleted: Set<String> = []
    var anchor = anchor
    var follows = 0
    while true {
        let changes = try await place.changes(since: anchor)
        updated.formUnion(changes.updated.map(\.id))
        deleted.formUnion(changes.deleted)
        anchor = changes.anchor
        try #require(updated.count + deleted.count < 1000 && follows < 20, "never ends")
        follows += 1
        if !changes.more { return (updated, deleted, anchor) }
    }
}

@Test func changesSpanSpaces() async throws {
    let server = FakeServer(spaces: [home, shared])
    let place = place(server)
    let start = try await place.anchor()
    server.change { spaces, nodes in
        nodes = [node(file("a"), in: home), node(file("b"), in: home), node(file("c"), in: shared)]
        spaces[0].state = "s3"
        spaces[0].changes = [
            "s1": .init(created: [file("a")], newState: "s2", hasMore: true),
            "s2": .init(updated: [file("b")], newState: "s3"),
        ]
        spaces[1].state = "s2"
        spaces[1].changes = ["s1": .init(created: [file("c")], destroyed: [file("d")], newState: "s2")]
    }
    let found = try await follow(place, from: start)
    #expect(found.updated.isSuperset(of: [file("a"), file("b"), file("c")]))
    #expect(found.deleted == [file("d")])
    try await isUpToDate(place, found.anchor)
}

/// Nothing but the spaces comes, and the anchor stays, so the system stops asking.
private func isUpToDate(_ place: FilesPlace, _ anchor: PlaceAnchor) async throws {
    let changes = try await place.changes(since: anchor)
    #expect(changes.updated.allSatisfy(\.isSpace) && changes.deleted.isEmpty)
    #expect(!changes.more && changes.anchor == anchor)
}

@Test func aQuietPlaceKeepsItsAnchor() async throws {
    let place = place(FakeServer(spaces: [home, shared]))
    try await isUpToDate(place, place.anchor())
}

/// The old space says that the file is gone, the new one that it came.
@Test func aFileMovedToAnotherSpaceStays() async throws {
    let server = FakeServer(spaces: [home, shared])
    let place = place(server)
    let start = try await place.anchor()
    server.change { spaces, nodes in
        nodes = [node(file("a"), in: shared)]
        spaces[0].state = "s2"
        spaces[0].changes = ["s1": .init(destroyed: [file("a")], newState: "s2")]
        spaces[1].state = "s2"
        spaces[1].changes = ["s1": .init(created: [file("a")], newState: "s2")]
    }
    let found = try await follow(place, from: start)
    #expect(found.updated.contains(file("a")))
    #expect(found.deleted.isEmpty)
}

@Test func manyChangesAreReadInBatches() async throws {
    let server = FakeServer(spaces: [home])
    let place = place(server)
    let start = try await place.anchor()
    let ids = (1...250).map { file("\($0)") }
    server.change { spaces, nodes in
        nodes = ids.map { node($0, in: home) }
        spaces[0].state = "s2"
        spaces[0].changes = ["s1": .init(created: ids, newState: "s2")]
    }
    #expect(try await follow(place, from: start).updated.isSuperset(of: ids))
}

@Test func aNewSpaceAppears() async throws {
    let server = FakeServer(spaces: [home])
    let place = place(server)
    let start = try await place.anchor()
    server.change { spaces, _ in spaces.append(shared) }
    let found = try await follow(place, from: start)
    #expect(found.updated.contains(shared.root))
    try await isUpToDate(place, found.anchor)
}

@Test func lostSpaceIsDeleted() async throws {
    let server = FakeServer(spaces: [home, shared])
    let place = place(server)
    let start = try await place.anchor()
    server.change { spaces, _ in spaces.removeLast() }
    let found = try await follow(place, from: start)
    #expect(found.deleted == [shared.root])
    #expect(try await follow(place, from: found.anchor).deleted.isEmpty)
}

@Test func expiredStateListsAgain() async throws {
    let server = FakeServer(spaces: [home])
    let place = place(server)
    let start = try await place.anchor()
    server.change { spaces, _ in spaces[0].state = "s9" }
    await #expect(throws: PlaceError.expired) { try await place.changes(since: start) }
}

@Test func deniedNodeDisappears() async throws {
    let server = FakeServer(spaces: [home])
    let place = place(server)
    let start = try await place.anchor()
    server.change { spaces, _ in
        spaces[0].state = "s2"
        spaces[0].changes = ["s1": .init(updated: [file("secret")], newState: "s2")]
    }
    #expect(try await follow(place, from: start).deleted == [file("secret")])
    await #expect(throws: PlaceError.gone) { try await place.item(file("secret")) }
    await #expect(throws: PlaceError.gone) { try await place.children(of: folder("secret"), after: nil) }
}

@Test func anAnchorSurvivesBeingStored() async throws {
    let anchor = try await place(FakeServer(spaces: [home, shared])).anchor()
    #expect(PlaceAnchor(anchor.data) == anchor)
    #expect(!String(decoding: anchor.data, as: UTF8.self).contains("Papers"))
    #expect(PlaceAnchor(Data("{\"format\":2,\"spaces\":{}}".utf8)) == nil)
    #expect(PlaceAnchor(Data("other".utf8)) == nil)
}

private func version(in file: URL) throws -> Int? {
    defer { try? FileManager.default.removeItem(at: file) }
    return try JSONDecoder().decode([String: Int].self, from: Data(contentsOf: file))["bytes of version"]
}

/// The second kind goes through a session, as in the extension.
private func downloading(_ server: FakeServer) -> [FilesPlace] {
    var places = [
        FilesPlace(
            homeName: "Home", client: { _ in try server.client() },
            fetch: { _, request, _ in try server.download(request) })
    ]
    #if canImport(ObjectiveC)
        places.append(place(server))
    #endif
    return places
}

@Test func aDownloadCarriesItsVersion() async throws {
    for place in downloading(FakeServer(spaces: [home], nodes: [node(file("a"), in: home)])) {
        let (bytes, item) = try await place.download(file("a"))
        #expect(try version(in: bytes) == 7)
        #expect(item.contentVersion == 7)
        await #expect(throws: PlaceError.gone) { try await place.download(file("other")) }
    }
}

/// Somebody saves between asking for the item and its bytes.
@Test func aDownloadNeverMixesVersions() async throws {
    let server = FakeServer(spaces: [home], nodes: [node(file("a"), in: home)])
    for (place, next) in zip(downloading(server), 8...) {
        server.raceNextDownload { $0[0].content = next }
        let (bytes, item) = try await place.download(file("a"))
        #expect(try version(in: bytes) == next)
        #expect(item.contentVersion == Int64(next))
    }
}

@Test func theSystemNoticesANewNameOrRight() async throws {
    let server = FakeServer(spaces: [shared])
    let place = place(server)
    var seen: Set<String> = [try await place.topLevel()[0].metadataVersion]
    server.change { spaces, _ in spaces[0].name = String(repeating: "Archive", count: 60) }
    seen.insert(try await place.topLevel()[0].metadataVersion)
    server.change { spaces, _ in spaces[0].canEdit = true }
    seen.insert(try await place.topLevel()[0].metadataVersion)
    #expect(seen.count == 3)
    #expect(seen.allSatisfy { $0.utf8.count <= 128 })
}
