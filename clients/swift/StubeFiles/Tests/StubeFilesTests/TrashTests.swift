import Foundation
import Testing

@testable import StubeFiles

private let home = FakeServer.Space(id: "home")
private let papers = FakeServer.Space(id: "papers", name: "Papers")

private func place(_ server: FakeServer) -> FilesPlace {
    FilesPlace(homeName: "Home") { _ in try server.client() }
}

private func node(_ id: String, _ name: String, in space: FakeServer.Space = home) -> FakeServer.Node {
    .init(id: id, name: name, parent: space.root, space: space.id)
}

private func server(_ trash: [FakeServer.Node], nodes: [FakeServer.Node] = []) -> FakeServer {
    let server = FakeServer(spaces: [home, papers], nodes: nodes)
    server.trash = trash
    return server
}

private func trashed(_ place: FilesPlace) async throws -> [PlaceItem] {
    var (items, cursor): ([PlaceItem], TrashCursor?) = ([], nil)
    repeat {
        let page = try await place.trashed(after: cursor)
        items += page.items
        cursor = page.next
    } while cursor != nil
    return items
}

@Test func trashShowsWhatTheServerHolds() async throws {
    let files = (1...3).map { node(file("\($0)"), "\($0).txt") } + [node(folder("trip"), "Trip", in: papers)]
    let items = try await trashed(place(server(files, nodes: [node(file("live"), "Live.txt")])))
    #expect(items.map(\.name) == ["1.txt", "2.txt", "3.txt", "Trip"])
    #expect(items.allSatisfy { $0.isTrashed && $0.canEdit })
}

@Test func trashingMovesTheItemThere() async throws {
    let server = server([], nodes: [node(file("a"), "A.txt")])
    let place = place(server)
    let live = try await place.item(file("a"))
    try await place.trash(file("a"), withContents: true)
    await #expect(throws: PlaceError.gone) { try await place.item(file("a")) }
    let item = try await place.itemOrTrashed(file("a"))
    #expect(item.isTrashed && !live.isTrashed)
    #expect(item.metadataVersion != live.metadataVersion)
}

@Test func restoreReturnsToItsFolder() async throws {
    let server = server([node(file("a"), "A.txt")], nodes: [node(folder("trip"), "Trip")])
    let item = try await place(server).change(file("a"), base: 1, name: nil, folder: folder("trip"))
    #expect(item.parent == folder("trip"))
    #expect(!item.isTrashed)
    #expect(server.trash.isEmpty)
}

@Test func aRestoredFileLeavesTheOneWithItsNameAlone() async throws {
    let server = server([node(file("a"), "A.txt")], nodes: [node(file("b"), "A.txt")])
    let item = try await place(server).change(file("a"), base: 1, name: "A.txt", folder: home.root)
    #expect(item.name == "A (1).txt")
    #expect(server.nodes.first { $0.id == file("b") }?.name == "A.txt")
}

/// Two files of one name may lie there, and the system may want to number one.
@Test func aNameInTheTrashStays() async throws {
    let server = server([node(file("a"), "A.txt")])
    let item = try await place(server).change(file("a"), base: 1, name: "A 2.txt", folder: nil)
    #expect(item.isTrashed && item.name == "A.txt")
    #expect(server.trashed == [file("a")])
}

@Test func aFolderCannotBeRestoredIntoAnotherSpace() async throws {
    let server = server([node(folder("trip"), "Trip")])
    await #expect(throws: PlaceError.refused(status: 409)) {
        try await place(server).change(folder("trip"), base: 1, name: nil, folder: papers.root)
    }
    #expect(server.trashed == [folder("trip")])
}

@Test func onlyTheTrashDeletesForGood() async throws {
    let server = server([node(file("a"), "A.txt"), node(folder("trip"), "Trip")], nodes: [node(file("b"), "B.txt")])
    let place = place(server)
    try await place.deleteForGood(file("a"))
    try await place.deleteForGood(folder("trip"))
    #expect(server.trash.isEmpty)
    // A repeat after a lost reply.
    try await place.deleteForGood(file("a"))
    // Somebody restored it meanwhile.
    await #expect(throws: PlaceError.refused(status: 404)) { try await place.deleteForGood(file("b")) }
    #expect(server.nodes.map(\.id) == [file("b")])
}

/// The system repeats a deletion whose answer was lost. By then the file lies in the trash.
@Test func aRepeatedDeletionStaysInTheTrash() async throws {
    let server = server([], nodes: [node(file("a"), "A.txt")])
    let place = place(server)
    let known = try await place.item(file("a")).metadataVersion
    server.fail(.init(request: "DELETE nodes/a", arrives: true))
    await #expect(throws: URLError.self) { try await place.delete(file("a"), known: known, withContents: true) }
    try await place.delete(file("a"), known: known, withContents: true)
    #expect(server.trashed == [file("a")])
    let inTrash = try await place.itemOrTrashed(file("a")).metadataVersion
    try await place.delete(file("a"), known: inTrash, withContents: true)
    #expect(server.trash.isEmpty)
}

@Test func aViewerSeesTheTrashAndLeavesItAlone() async throws {
    var view = papers
    view.canEdit = false
    let server = FakeServer(spaces: [view])
    server.trash = [node(file("a"), "A.txt", in: view)]
    let place = place(server)
    #expect(try await trashed(place).map(\.canEdit) == [false])
    await #expect(throws: PlaceError.refused(status: 403)) { try await place.deleteForGood(file("a")) }
    await #expect(throws: PlaceError.refused(status: 403)) {
        try await place.change(file("a"), base: 1, name: nil, folder: view.root)
    }
    #expect(server.trashed == [file("a")])
}

@Test func aSpaceThatIsLostHidesItsTrash() async throws {
    let server = server([node(file("a"), "A.txt", in: papers)])
    let place = place(server)
    server.change { spaces, _ in spaces.removeLast() }
    #expect(try await trashed(place).isEmpty)
    await #expect(throws: PlaceError.gone) { try await place.itemOrTrashed(file("a")) }
}

@Test func whatSomebodyTrashedMovesThereOnTheDevice() async throws {
    let server = server([])
    let place = place(server)
    let start = try await place.anchor()
    server.change { spaces, _ in
        spaces[0].state = "s2"
        spaces[0].changes["s1"] = .init(destroyed: [file("a"), file("b")], newState: "s2")
    }
    server.trash = [node(file("a"), "A.txt")]
    let changes = try await place.changes(since: start)
    #expect(changes.updated.filter(\.isTrashed).map(\.id) == [file("a")])
    #expect(changes.deleted == [file("b")])
}

@Test func theDeviceCanTellThatAnItemLiesInTheTrash() async throws {
    let item = try await place(server([node(file("a"), "A.txt")])).itemOrTrashed(file("a"))
    let known = try #require(
        PlaceItem(
            id: item.id, parent: nil, name: item.name, contentVersion: "\(item.contentVersion)",
            metadataVersion: item.metadataVersion))
    #expect(known.isTrashed && known.metadataVersion == item.metadataVersion && known.size == item.size)
}
