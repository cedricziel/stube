import Foundation
import Testing

@testable import StubeAPI
@testable import StubeFiles

private let home = FakeServer.Space(id: "home")

private func place(_ server: FakeServer) -> FilesPlace {
    FilesPlace(
        homeName: "Home", draftLabel: "edited on Anna's Mac", client: { _ in try server.client() },
        fetch: { _, request, _ in try server.download(request) }, digest: { try Data(contentsOf: $0) }, part: 4)
}

private func draft(_ text: String) throws -> URL {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try Data(text.utf8).write(to: file)
    return file
}

private func letter(in space: FakeServer.Space = home) -> FakeServer.Node {
    .init(id: file("letter"), name: "Letter.txt", parent: space.root, space: space.id, blob: "hash of old")
}

/// The names in the server's folders and what each file holds.
private func contents(_ server: FakeServer) -> [String: String] {
    Dictionary(uniqueKeysWithValues: server.nodes.map { ($0.name, $0.blob ?? "") })
}

@Test func aNewFileArrivesWhole() async throws {
    let server = FakeServer(spaces: [home])
    let item = try await place(server).add(draft("ten letters"), named: "New.txt", to: home.root, draft: "d")
    #expect(item.name == "New.txt")
    #expect(item.parent == home.root)
    #expect(contents(server) == ["New.txt": "hash of ten letters"])
    #expect(server.requests.filter { $0.hasPrefix("PATCH") }.count == 3)
}

@Test func anEmptyFileIsAFileToo() async throws {
    let server = FakeServer(spaces: [home])
    _ = try await place(server).add(draft(""), named: "Empty.txt", to: home.root, draft: "d")
    #expect(contents(server) == ["Empty.txt": "hash of "])
}

@Test(arguments: [true, false]) func resumesAfterADrop(arrives: Bool) async throws {
    let server = FakeServer(spaces: [home])
    server.fail(.init(request: "PATCH uploads/", after: 1, arrives: arrives))
    _ = try await place(server).add(draft("ten letters"), named: "New.txt", to: home.root, draft: "d")
    #expect(contents(server) == ["New.txt": "hash of ten letters"])
    #expect(server.uploads.count == 1)
}

/// The system starts the extension again and asks it to save the same draft.
@Test func resumesInANewProcess() async throws {
    let server = FakeServer(spaces: [home], nodes: [letter()])
    let draft = try draft("ten letters")
    server.fail(.init(request: "PATCH uploads/", after: 1, arrives: false))
    server.fail(.init(request: "HEAD uploads/", arrives: false))
    await #expect(throws: URLError.self) {
        try await place(server).replace(file("letter"), with: draft, base: 7, named: "Letter.txt", in: home.root)
    }
    #expect(server.uploads[0].bytes.count == 4)
    _ = try await place(server).replace(file("letter"), with: draft, base: 7, named: "Letter.txt", in: home.root)
    #expect(contents(server) == ["Letter.txt": "hash of ten letters"])
    #expect(server.uploads.count == 1)
    #expect(server.requests.filter { $0.hasPrefix("PATCH") }.count == 3)
}

@Test func anExpiredUploadStartsAgain() async throws {
    let server = FakeServer(spaces: [home])
    server.fail(.init(request: "PATCH uploads/", after: 1, arrives: false))
    server.fail(.init(request: "HEAD uploads/", arrives: false))
    let draft = try draft("ten letters")
    let place = place(server)
    await #expect(throws: URLError.self) { try await place.add(draft, named: "New.txt", to: home.root, draft: "d") }
    server.expireUpload()
    _ = try await place.add(draft, named: "New.txt", to: home.root, draft: "d")
    #expect(contents(server) == ["New.txt": "hash of ten letters"])
}

@Test func droppedBytesAreSentAgain() async throws {
    let server = FakeServer(spaces: [home])
    let draft = try draft("new")
    server.fail(.init(request: "POST files", arrives: false))
    await #expect(throws: URLError.self) {
        try await place(server).add(draft, named: "New.txt", to: home.root, draft: "d")
    }
    server.expireUpload()
    _ = try await place(server).add(draft, named: "New.txt", to: home.root, draft: "d")
    #expect(contents(server) == ["New.txt": "hash of new"])
}

@Test func lostReplyAddsOneVersion() async throws {
    let server = FakeServer(spaces: [home], nodes: [letter()])
    let draft = try draft("new")
    server.fail(.init(request: "PUT files/letter/content", arrives: true))
    await #expect(throws: URLError.self) {
        try await place(server).replace(file("letter"), with: draft, base: 7, named: "Letter.txt", in: home.root)
    }
    let saved = try await place(server).replace(
        file("letter"), with: draft, base: 7, named: "Letter.txt", in: home.root)
    #expect(saved.item.contentVersion == 8)
    #expect(!saved.isStale)
    #expect(contents(server) == ["Letter.txt": "hash of new"])
}

/// The server forgets keys after a while.
@Test func aRepeatWithoutItsKeyMakesNoCopy() async throws {
    let server = FakeServer(spaces: [home], nodes: [letter()])
    let draft = try draft("new")
    _ = try await place(server).replace(file("letter"), with: draft, base: 7, named: "Letter.txt", in: home.root)
    server.change { _, _ in server.replies = [:] }
    let again = try await place(server).replace(
        file("letter"), with: draft, base: 7, named: "Letter.txt", in: home.root)
    #expect(!again.isStale)
    #expect(contents(server) == ["Letter.txt": "hash of new"])
}

/// Reported as a collision, the system would rename the file that has the name, also when it is
/// somebody else's.
@Test func takenNameLeavesTheOtherFileAlone() async throws {
    let server = FakeServer(spaces: [home], nodes: [letter()])
    server.fail(.init(request: "POST files", arrives: true))
    await #expect(throws: URLError.self) {
        try await place(server).add(draft("mine"), named: "Letter.txt", to: home.root, draft: "d")
    }
    let item = try await place(server).add(draft("mine"), named: "Letter.txt", to: home.root, draft: "d")
    #expect(item.name == "Letter (1).txt")
    #expect(contents(server) == ["Letter.txt": "hash of old", "Letter (1).txt": "hash of mine"])
}

@Test func equalBytesAreAdopted() async throws {
    let server = FakeServer(spaces: [home], nodes: [letter()])
    let item = try await place(server).add(draft("old"), named: "Letter.txt", to: home.root, draft: "d")
    #expect(item.id == file("letter"))
    #expect(server.nodes.count == 1)
}

@Test func helperFilesStayLocal() {
    for name in [".DS_Store", "._Letter.txt", "~$Letter.docx", ".~lock.Letter.odt#", "~WRL0001.tmp", "Icon\r"] {
        #expect(FilesPlace.staysLocal(name), "\(name)")
    }
    for name in ["Letter.txt", ".profile", "notes.tmp", "~", "Icon"] {
        #expect(!FilesPlace.staysLocal(name), "\(name)")
    }
}

@Test func staleDraftIsSavedBeside() async throws {
    var other = letter()
    other.content = 8
    other.blob = "hash of theirs"
    let server = FakeServer(spaces: [home], nodes: [other])
    let saved = try await place(server).replace(
        file("letter"), with: draft("mine"), base: 7, named: "Letter.txt", in: home.root)
    #expect(saved.isStale)
    #expect(saved.item.contentVersion == 8)
    #expect(
        contents(server) == ["Letter.txt": "hash of theirs", "Letter (edited on Anna's Mac).txt": "hash of mine"])
}

@Test func conflictTwiceMakesTwoCopies() async throws {
    var other = letter()
    other.content = 9
    let server = FakeServer(spaces: [home], nodes: [other])
    let place = place(server)
    for (base, text) in [(7 as Int64, "one"), (8, "two")] {
        // A lost reply does not add a third.
        server.fail(.init(request: "POST files", arrives: true))
        await #expect(throws: URLError.self) {
            try await place.replace(file("letter"), with: draft(text), base: base, named: "Letter.txt", in: home.root)
        }
        _ = try await place.replace(file("letter"), with: draft(text), base: base, named: "Letter.txt", in: home.root)
    }
    #expect(server.nodes.count == 3)
    #expect(Set(server.nodes.map { $0.blob! }) == ["hash of old", "hash of one", "hash of two"])
}

/// The system may send the draft again as a new file, or drop it.
@Test func aDraftOfAFileThatIsGoneIsSavedOnce() async throws {
    let server = FakeServer(spaces: [home])
    let place = place(server)
    await #expect(throws: PlaceError.gone) {
        try await place.replace(
            file("letter"), with: draft("mine"), base: 7, named: "Letter.txt", in: home.root)
    }
    #expect(contents(server) == ["Letter.txt": "hash of mine"])
    _ = try await place.add(draft("mine"), named: "Letter.txt", to: home.root, draft: "new")
    #expect(contents(server) == ["Letter.txt": "hash of mine"])
}

@Test func refusedDraftIsKept() async throws {
    var papers = FakeServer.Space(id: "papers", name: "Papers")
    papers.canEdit = false
    let server = FakeServer(spaces: [papers], nodes: [letter(in: papers)])
    let place = place(server)
    await #expect(throws: PlaceError.refused(status: 403)) {
        try await place.replace(
            file("letter"), with: draft("mine"), base: 7, named: "Letter.txt", in: papers.root)
    }
    await #expect(throws: PlaceError.refused(status: 403)) {
        try await place.add(draft("mine"), named: "New.txt", to: papers.root, draft: "d")
    }
    #expect(contents(server) == ["Letter.txt": "hash of old"])
}

/// The server keeps its refusal under the key.
@Test func aRefusedDraftIsSentOnceItIsAllowed() async throws {
    var papers = FakeServer.Space(id: "papers", name: "Papers")
    papers.canEdit = false
    let server = FakeServer(spaces: [papers], nodes: [letter(in: papers)])
    let place = place(server)
    let (changed, new) = (try draft("mine"), try draft("new"))
    func save() async throws {
        _ = try await place.replace(file("letter"), with: changed, base: 7, named: "Letter.txt", in: papers.root)
    }
    func add() async throws { _ = try await place.add(new, named: "New.txt", to: papers.root, draft: "d") }
    await #expect(throws: PlaceError.refused(status: 403)) { try await save() }
    await #expect(throws: PlaceError.refused(status: 403)) { try await add() }
    server.change { spaces, _ in spaces[0].canEdit = true }
    try await save()
    try await add()
    #expect(contents(server) == ["Letter.txt": "hash of mine", "New.txt": "hash of new"])
}

/// The file and the folder it was in are out of reach, so the draft has nowhere to go.
@Test func aDraftWithoutAFolderIsRefused() async throws {
    let server = FakeServer(spaces: [home])
    await #expect(throws: PlaceError.refused(status: 404)) {
        try await place(server).replace(
            file("letter"), with: draft("mine"), base: 7, named: "Letter.txt", in: folder("lost"))
    }
}

@Test func aLongNameLeavesRoomForTheLabel() {
    let long = String(repeating: "ä", count: 125) + ".txt"
    let name = FilesPlace.name(long, labelled: "edited on a/b: Mac")
    #expect(name.utf8.count <= 255)
    #expect(name.hasSuffix(" (edited on a-b- Mac).txt"))
    #expect(FilesPlace.name("README", labelled: "l") == "README (l)")
    #expect(FilesPlace.name(".profile", labelled: "l") == ".profile (l)")
}
