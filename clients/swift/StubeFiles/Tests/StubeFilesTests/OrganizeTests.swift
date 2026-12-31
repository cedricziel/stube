import Foundation
import Testing

@testable import StubeFiles

private let home = FakeServer.Space(id: "home")

private func place(_ server: FakeServer) -> FilesPlace {
    FilesPlace(homeName: "Home") { _ in try server.client() }
}

private func node(_ id: String, _ name: String, in parent: String = home.root) -> FakeServer.Node {
    .init(id: id, name: name, parent: parent, space: home.id)
}

@Test func renameKeepsTheItem() async throws {
    let server = FakeServer(spaces: [home], nodes: [node(folder("trip"), "Trip"), node(file("a"), "Old.txt")])
    let item = try await place(server).change(file("a"), base: 1, name: "New.txt", folder: folder("trip"))
    #expect(item.id == file("a"))
    #expect(item.name == "New.txt")
    #expect(item.parent == folder("trip"))
    #expect(item.contentVersion == 7)
}

@Test func lostRenameShowsTheServersName() async throws {
    var renamed = node(file("a"), "Theirs.txt")
    renamed.version = 2
    let server = FakeServer(spaces: [home], nodes: [renamed])
    let item = try await place(server).change(file("a"), base: 1, name: "Mine.txt", folder: nil)
    #expect(item.name == "Theirs.txt")
    #expect(server.nodes[0].name == "Theirs.txt")
}

@Test func aRenameToATakenNameLeavesTheOtherFileAlone() async throws {
    let server = FakeServer(spaces: [home], nodes: [node(file("a"), "A.txt"), node(file("b"), "B.txt")])
    let item = try await place(server).change(file("a"), base: 1, name: "B.txt", folder: nil)
    #expect(item.name == "B (1).txt")
    #expect(server.nodes.map(\.name) == ["B (1).txt", "B.txt"])
}

@Test func aFolderWithATakenNameGetsANumber() async throws {
    let server = FakeServer(spaces: [home], nodes: [node(folder("a"), "Trip"), node(folder("b"), "Trip (1)")])
    server.fail(.init(request: "POST folders", after: 2, arrives: true))
    await #expect(throws: URLError.self) {
        try await place(server).addFolder(named: "Trip", to: home.root, draft: "d")
    }
    let item = try await place(server).addFolder(named: "Trip", to: home.root, draft: "d")
    #expect(item.name == "Trip (2)")
    #expect(server.nodes.map(\.name) == ["Trip", "Trip (1)", "Trip (2)"])
}

@Test func aNewFolderIsMadeOnce() async throws {
    let server = FakeServer(spaces: [home])
    server.fail(.init(request: "POST folders", arrives: true))
    await #expect(throws: URLError.self) {
        try await place(server).addFolder(named: "Trip", to: home.root, draft: "d")
    }
    let item = try await place(server).addFolder(named: "Trip", to: home.root, draft: "d")
    #expect(item.kind == .folder)
    #expect(server.nodes.map(\.name) == ["Trip"])
}

@Test func trashNeverDeletes() async throws {
    let server = FakeServer(spaces: [home], nodes: [node(file("a"), "A.txt")])
    let place = place(server)
    server.fail(.init(request: "DELETE nodes/a", arrives: true))
    await #expect(throws: URLError.self) { try await place.trash(file("a"), withContents: false) }
    // A repeat finds nothing, which is what was asked for.
    try await place.trash(file("a"), withContents: false)
    #expect(server.nodes.isEmpty)
    #expect(server.trashed == [file("a")])
    #expect(server.requests.filter { $0.hasPrefix("DELETE") }.allSatisfy { $0 == "DELETE nodes/a" })
}

/// Somebody may have added a file since the device listed the folder.
@Test func aFolderThatIsNotEmptyStays() async throws {
    let server = FakeServer(
        spaces: [home], nodes: [node(folder("trip"), "Trip"), node(file("a"), "A.txt", in: folder("trip"))])
    let place = place(server)
    await #expect(throws: PlaceError.notEmpty) { try await place.trash(folder("trip"), withContents: false) }
    #expect(server.trashed.isEmpty)
    try await place.trash(folder("trip"), withContents: true)
    #expect(server.trashed == [folder("trip")])
}

@Test func spacesCannotBeChanged() async throws {
    let server = FakeServer(spaces: [home], nodes: [.init(id: home.root, name: "", space: home.id)])
    let place = place(server)
    await #expect(throws: PlaceError.refused(status: 403)) {
        try await place.change(home.root, base: 1, name: "Mine", folder: nil)
    }
    await #expect(throws: PlaceError.refused(status: 403)) { try await place.trash(home.root, withContents: true) }
    #expect(server.requests.allSatisfy { !$0.hasPrefix("PATCH") && !$0.hasPrefix("DELETE") })
}

@Test func aViewerChangesNothing() async throws {
    var papers = home
    papers.canEdit = false
    let server = FakeServer(spaces: [papers], nodes: [node(file("a"), "A.txt")])
    let place = place(server)
    await #expect(throws: PlaceError.refused(status: 403)) {
        try await place.change(file("a"), base: 1, name: "B.txt", folder: nil)
    }
    await #expect(throws: PlaceError.refused(status: 403)) { try await place.trash(file("a"), withContents: true) }
    await #expect(throws: PlaceError.refused(status: 403)) {
        try await place.addFolder(named: "Trip", to: papers.root, draft: "d")
    }
    #expect(server.nodes.map(\.name) == ["A.txt"])
}

/// The system hands over only what changed, so its item lacks dates and size.
@Test func theDeviceCanTellAnItemFromItsVersion() async throws {
    var papers = FakeServer.Space(id: "papers", name: "Papers")
    papers.canEdit = false
    let server = FakeServer(
        spaces: [home, papers],
        nodes: [
            node(file("a"), "A.txt"), node(folder("trip"), "Trip"),
            .init(id: file("b"), name: "B.txt", parent: papers.root, space: papers.id),
        ])
    let place = place(server)
    var items = try await place.topLevel()
    for id in [file("a"), folder("trip"), file("b")] { items.append(try await place.item(id)) }
    for item in items {
        let known = try #require(
            PlaceItem(
                id: item.id, parent: item.parent, name: item.name, contentVersion: "\(item.contentVersion)",
                metadataVersion: item.metadataVersion))
        #expect(known.metadataVersion == item.metadataVersion)
        #expect(known.metadataVersion.utf8.count <= 128)
        #expect(known.kind == item.kind)
        #expect(known.isSpace == item.isSpace)
        #expect(known.canEdit == item.canEdit)
        #expect(known.size == item.size)
        #expect(known.contentVersion == item.contentVersion)
        #expect(known.version == item.version)
        #expect(known.created == item.created)
        #expect(abs((known.modified ?? .distantPast).timeIntervalSince(item.modified ?? .distantPast)) < 0.001)
    }
}

@Test func anUnknownVersionTellsNothing() {
    #expect(PlaceItem(id: file("a"), parent: nil, name: "A", contentVersion: "1", metadataVersion: "") == nil)
    #expect(PlaceItem.version(from: "12_true_0_0_5") == 12)
    #expect(PlaceItem.version(from: "") == nil)
}
