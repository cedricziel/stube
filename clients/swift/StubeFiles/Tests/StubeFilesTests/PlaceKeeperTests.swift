import Foundation
import Testing

@testable import StubeFiles

private actor System: SystemPlaces {
    private(set) var names: [String: String] = [:]
    private var drafts = false
    /// After how many questions the system notices an edit.
    private var notices: Int?
    private var stuck = false
    private var refuses = false
    private var rescues = false
    private var allowed = true
    private var overtaken = false
    private var whileAsked: (@Sendable () async throws -> Void)?
    private(set) var checked: [String] = []

    func identifiers() -> [String] { names.keys.sorted() }
    func add(_ identifier: String, name: String) throws {
        if refuses { throw CocoaError(.featureUnsupported) }
        names[identifier] = name
    }
    func remove(_ identifier: String) throws {
        if stuck { throw CocoaError(.featureUnsupported) }
        names[identifier] = nil
        if overtaken { throw CocoaError(.fileNoSuchFile) }
    }
    /// As on the Mac.
    func rescueDrafts() { rescues = true }
    func removeKeepingDrafts(_ identifier: String) throws -> Removal {
        guard rescues else { return .impossible }
        try remove(identifier)
        return .removed(drafts: holds ? URL(filePath: "/Users/anna/Stube Hub (kept)") : nil)
    }
    func hasDrafts(_ identifier: String) async throws -> Bool {
        try await whileAsked?()
        if let notices { self.notices = notices - 1 }
        return holds
    }
    private var holds: Bool { drafts || notices.map { $0 <= 0 } ?? false }
    /// The other process took the place out a moment earlier.
    func overtake() { overtaken = true }
    func jam() { stuck = true }
    func whileAskedForDrafts(_ work: @escaping @Sendable () async throws -> Void) { whileAsked = work }
    func holdDraft(_ value: Bool) { drafts = value }
    func noticeDraft(after questions: Int) { notices = questions }
    func refuse() { refuses = true }
    func isAllowed(_ identifier: String) -> Bool { allowed }
    func allow(_ value: Bool) { allowed = value }
    func checkForChanges(_ identifier: String) { checked.append(identifier) }
}

private struct Rig {
    let system = System()
    let tokens = Tokens(["code", "code2"])
    private let stores = Stores()
    var watch = Duration.zero
    let kept = Kept()

    var keeper: PlaceKeeper {
        PlaceKeeper(
            places: system, pause: .zero, watch: watch, kept: { [kept] in kept.add($0) },
            signIn: { [tokens, stores] in SignIn(store: stores.at($0), send: tokens.send) })
    }

    func token(_ owner: PlaceOwner) -> String? { stores.at(owner.identifier).token }
    func signIn(_ owner: PlaceOwner) throws {
        try stores.at(owner.identifier).save(StoredSignIn(server: "https://home.example", refreshToken: "new"))
    }
    func lose(_ owner: PlaceOwner) throws { try stores.at(owner.identifier).save(nil) }
}

private final class Kept: @unchecked Sendable {
    private let lock = NSLock()
    private var all: [URL] = []
    func add(_ folder: URL) { lock.withLock { all.append(folder) } }
    var folders: [URL] { lock.withLock { all } }
}

private final class Stores: @unchecked Sendable {
    private let lock = NSLock()
    private var all: [String: Memory] = [:]
    func at(_ identifier: String) -> Memory {
        lock.withLock {
            let store = all[identifier] ?? Memory()
            all[identifier] = store
            return store
        }
    }
}

private let flat = PlaceOwner(account: "aBc_-1", household: "stube:core:household:flat")
private let cabin = PlaceOwner(account: "aBc_-1", household: "stube:core:household:cabin")

private func turnOn(_ rig: Rig, _ owner: PlaceOwner = flat, code: String = "code") async throws {
    try await rig.keeper.turnOn(code: code, server: "https://home.example", name: "Flat", owner: owner)
}

@Test func addsThePlaceWithItsSignIn() async throws {
    let rig = Rig()
    #expect(try await rig.keeper.state() == .off)
    try await turnOn(rig)
    #expect(try await rig.keeper.state() == .on(flat))
    #expect(await rig.system.names == [flat.identifier: "Flat"])
    #expect(rig.token(flat) == "r1")
}

@Test func onlyASignedInPlaceLooksForChanges() async throws {
    let rig = Rig()
    try await rig.keeper.checkForChanges()
    #expect(await rig.system.checked.isEmpty)
    try await turnOn(rig)
    try await rig.keeper.checkForChanges()
    #expect(await rig.system.checked == [flat.identifier])
    try rig.lose(flat)
    try await rig.keeper.checkForChanges()
    #expect(await rig.system.checked == [flat.identifier])
}

@Test func aPlaceCanBeTurnedOffInTheSettings() async throws {
    let rig = Rig()
    await rig.system.allow(false)
    try await turnOn(rig)
    #expect(try await rig.keeper.state() == .disabled(flat))
    await rig.system.allow(true)
    #expect(try await rig.keeper.state() == .on(flat))
}

@Test func anEndedSignInMattersMoreThanTheSettings() async throws {
    let rig = Rig()
    try await turnOn(rig)
    await rig.system.allow(false)
    try rig.lose(flat)
    #expect(try await rig.keeper.state() == .ended(flat))
}

@Test func anIdentifierHasOnlyWhatTheSystemTakes() {
    #expect(flat.identifier.allSatisfy { $0.isHexDigit || $0 == "." })
    #expect(PlaceOwner(identifier: flat.identifier) == flat)
    #expect(PlaceOwner(identifier: "somebody else's") == nil)
}

@Test func aRefusedCodeAddsNothing() async throws {
    let rig = Rig()
    await #expect(throws: SignInError.codeRefused) { try await turnOn(rig, code: "old") }
    #expect(try await rig.keeper.state() == .off)
}

@Test func aRefusingSystemLeavesNoSignIn() async throws {
    let rig = Rig()
    await rig.system.refuse()
    await #expect(throws: CocoaError.self) { try await turnOn(rig) }
    #expect(rig.token(flat) == nil)
    #expect(rig.tokens.revoked == ["r1"])
}

@Test func anotherHouseholdReplacesIt() async throws {
    let rig = Rig()
    try await turnOn(rig)
    try await turnOn(rig, cabin, code: "code2")
    #expect(try await rig.keeper.state() == .on(cabin))
    #expect(await rig.system.names.count == 1)
    #expect(rig.token(flat) == nil)
}

@Test func removesThePlaceWhenNothingWaits() async throws {
    let rig = Rig()
    try await turnOn(rig)
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .off)
    #expect(rig.token(flat) == nil)
    #expect(rig.tokens.revoked == ["r1"])
}

@Test func aPlaceThatIsAlreadyGoneIsNoFailure() async throws {
    let rig = Rig()
    try await turnOn(rig)
    await rig.system.overtake()
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .off)
}

@Test func aPlaceThatStaysIsAFailure() async throws {
    let rig = Rig()
    try await turnOn(rig)
    await rig.system.jam()
    await #expect(throws: CocoaError.self) { try await rig.keeper.turnOff() }
}

@Test func aNewSignInDuringTheCleanupKeepsThePlace() async throws {
    let rig = Rig()
    try await turnOn(rig)
    try rig.lose(flat)
    await rig.system.whileAskedForDrafts { try rig.signIn(flat) }
    try await rig.keeper.tidy()
    #expect(try await rig.keeper.state() == .on(flat))
}

@Test func keepsThePlaceWhileADraftWaits() async throws {
    let rig = Rig()
    try await turnOn(rig)
    await rig.system.holdDraft(true)
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .ended(flat))
    #expect(rig.token(flat) == nil)

    await rig.system.holdDraft(false)
    try await rig.keeper.tidy()
    #expect(try await rig.keeper.state() == .off)
}

/// The system needs a moment to notice an edit.
@Test func keepsThePlaceWhenADraftShowsUpLate() async throws {
    var rig = Rig()
    rig.watch = .milliseconds(400)
    try await turnOn(rig)
    await rig.system.noticeDraft(after: 2)
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .ended(flat))
}

@Test func aDraftOfAnotherHouseholdNeverGetsTheNewSignIn() async throws {
    let rig = Rig()
    try await turnOn(rig)
    await rig.system.holdDraft(true)
    try await turnOn(rig, cabin, code: "code2")
    #expect(await rig.system.names.count == 2)
    #expect(rig.token(flat) == nil)
    #expect(try await rig.keeper.state() == .on(cabin))
}

@Test func tidyingKeepsAWorkingPlace() async throws {
    let rig = Rig()
    try await turnOn(rig)
    try await rig.keeper.tidy()
    #expect(try await rig.keeper.state() == .on(flat))
    try rig.lose(flat)
    try await rig.keeper.tidy()
    #expect(try await rig.keeper.state() == .off)
}

@Test func aClientOfAnEndedSignInTakesThePlaceOut() async throws {
    let rig = Rig()
    try await turnOn(rig)
    let place = rig.keeper.client(of: flat.identifier)
    _ = try await place(false)
    #expect(try await rig.keeper.state() == .on(flat))

    rig.tokens.goOffline(true)
    await #expect(throws: URLError.self) { _ = try await place(true) }
    #expect(try await rig.keeper.state() == .on(flat))

    rig.tokens.goOffline(false)
    rig.tokens.refuseAll()
    await #expect(throws: SignInError.ended) { _ = try await place(true) }
    for _ in 0..<500 where try await rig.keeper.state() != .off { try await Task.sleep(for: .milliseconds(10)) }
    #expect(try await rig.keeper.state() == .off)
}

@Test func anEndedSignInKeepsADraft() async throws {
    let rig = Rig()
    try await turnOn(rig)
    let place = rig.keeper.client(of: flat.identifier)
    await rig.system.holdDraft(true)
    rig.tokens.refuseAll()
    await #expect(throws: SignInError.ended) { _ = try await place(true) }
    // Time for a wrong removal to happen.
    try await Task.sleep(for: .milliseconds(100))
    #expect(try await rig.keeper.state() == .ended(flat))
}

@Test func endsHereEvenWithoutTheServer() async throws {
    let rig = Rig()
    try await turnOn(rig)
    rig.tokens.goOffline(true)
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .off)
    #expect(rig.token(flat) == nil)
}

@Test func namesTheFolderOfUnsentDrafts() async throws {
    let rig = Rig()
    await rig.system.rescueDrafts()
    try await turnOn(rig)
    await rig.system.holdDraft(true)
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .off)
    #expect(rig.kept.folders.map(\.lastPathComponent) == ["Stube Hub (kept)"])
}

@Test func namesNoFolderWhenNothingWaited() async throws {
    let rig = Rig()
    await rig.system.rescueDrafts()
    try await turnOn(rig)
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .off)
    #expect(rig.kept.folders.isEmpty)
}

/// The extension cannot name the folder to anybody, so it leaves that to Hub.
@Test func theExtensionLeavesDraftsToHub() async throws {
    let rig = Rig()
    await rig.system.rescueDrafts()
    try await turnOn(rig)
    await rig.system.holdDraft(true)
    rig.tokens.refuseAll()
    let place = rig.keeper.client(of: flat.identifier)
    await #expect(throws: SignInError.ended) { _ = try await place(true) }
    // Time for a wrong removal to happen.
    try await Task.sleep(for: .milliseconds(100))
    #expect(try await rig.keeper.state() == .ended(flat))
    #expect(rig.kept.folders.isEmpty)

    try await rig.keeper.tidy()
    #expect(try await rig.keeper.state() == .off)
    #expect(rig.kept.folders.count == 1)
}

@Test func anEditThatShowsUpLateIsKeptToo() async throws {
    var rig = Rig()
    rig.watch = .milliseconds(400)
    await rig.system.rescueDrafts()
    try await turnOn(rig)
    await rig.system.noticeDraft(after: 2)
    try await rig.keeper.turnOff()
    #expect(try await rig.keeper.state() == .off)
    #expect(rig.kept.folders.count == 1)
}

@Test func aNewSignInKeepsThePlaceOnTheMac() async throws {
    let rig = Rig()
    await rig.system.rescueDrafts()
    try await turnOn(rig)
    try rig.lose(flat)
    await rig.system.whileAskedForDrafts { try rig.signIn(flat) }
    try await rig.keeper.tidy()
    #expect(try await rig.keeper.state() == .on(flat))
}
