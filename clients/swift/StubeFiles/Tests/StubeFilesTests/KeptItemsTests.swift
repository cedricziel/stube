import Foundation
import Testing

@testable import StubeFiles

private let home = FakeServer.Space(id: "home")
private let letter = FakeServer.Node(id: file("a"), name: "Letter.pdf", parent: home.root, space: home.id)

private func store() -> KeptItems {
    KeptItems(file: URL.temporaryDirectory.appending(path: "kept-\(UUID().uuidString)/place"))
}

private func place(_ server: FakeServer, _ kept: KeptItems) -> FilesPlace {
    FilesPlace(homeName: "Home", kept: kept) { _ in try server.client() }
}

/// The system downloads what it is told to keep, and passes that on to what a folder holds.
@Test func keptFolderDownloadsItsFiles() async throws {
    let (server, kept) = (FakeServer(spaces: [home], nodes: [letter]), store())
    let place = place(server, kept)
    let before = try await place.topLevel()[0]
    let start = try await place.anchor()
    try await place.keep([home.root], true)

    let told = try await place.changes(since: start)
    let folder = try #require(told.updated.first { $0.id == home.root })
    #expect(folder.isKept && folder.metadataVersion != before.metadataVersion)
    #expect(try await place.topLevel()[0].isKept)
    #expect(try await !place.item(file("a")).isKept, "the folder's choice reaches it through the system")
}

@Test func aKeptFileIsToldOnceAlsoAfterARestart() async throws {
    let (server, kept) = (FakeServer(spaces: [home], nodes: [letter]), store())
    let start = try await place(server, kept).anchor()
    try await place(server, kept).keep([file("a")], true)

    let stored = try #require(PlaceAnchor(start.data))
    let told = try await place(server, kept).changes(since: stored)
    #expect(told.updated.first { $0.id == file("a") }?.isKept == true)
    let after = try await place(server, kept).changes(since: told.anchor)
    #expect(!after.updated.contains { $0.id == file("a") })

    try await place(server, kept).keep([file("a")], false)
    let released = try await place(server, kept).changes(since: after.anchor)
    #expect(released.updated.first { $0.id == file("a") }?.isKept == false)
}

@Test func anAnchorFromBeforeStillCounts() throws {
    let old = Data(#"{"format":1,"spaces":{"home":{"root":"r","state":"s1"}}}"#.utf8)
    #expect(PlaceAnchor(old)?.spaces["home"]?.state == "s1")
}

/// A change of a tag is answered without the server, and must not release the file.
@Test func theVersionSaysThatAnItemIsKept() async throws {
    let (server, kept) = (FakeServer(spaces: [home], nodes: [letter]), store())
    let place = place(server, kept)
    try await place.keep([home.root, file("a")], true)
    for item in [try await place.topLevel()[0], try await place.item(file("a"))] {
        let known = PlaceItem(
            id: item.id, parent: item.parent, name: item.name, contentVersion: "\(item.contentVersion)",
            metadataVersion: item.metadataVersion)
        #expect(known?.isKept == true && known?.isSpace == item.isSpace && known?.canEdit == item.canEdit)
        #expect(known?.isTrashed == false && known?.size == item.size)
        #expect(item.metadataVersion.utf8.count <= 128)
    }
}

@Test func aFileThatIsGoneIsNotKeptForEver() async throws {
    let (server, kept) = (FakeServer(spaces: [home], nodes: [letter]), store())
    let place = place(server, kept)
    try await place.keep([file("a")], true)
    let start = try await place.anchor()
    server.change { spaces, nodes in
        nodes = []
        spaces[0].state = "s2"
        spaces[0].changes["s1"] = .init(destroyed: [file("a")], newState: "s2")
    }
    #expect(try await place.changes(since: start).deleted == [file("a")])
    #expect(kept.ids.isEmpty)
}
