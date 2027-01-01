import Foundation
import StubeAPI

/// The account and household whose files a place shows. Its identifier names both, so a place
/// says whom it belongs to even without a sign-in.
public struct PlaceOwner: Sendable, Equatable {
    public let account: String
    public let household: String

    public init(account: String, household: String) {
        self.account = account
        self.household = household
    }

    /// Hex, because the system refuses `/` and `:` in it.
    var identifier: String { Self.hex(account) + "." + Self.hex(household) }

    init?(identifier: String) {
        let parts = identifier.split(separator: ".").map { Self.text(String($0)) }
        guard parts.count == 2, let account = parts[0], let household = parts[1] else { return nil }
        self.init(account: account, household: household)
    }

    private static func hex(_ text: String) -> String {
        text.utf8.map { ($0 < 16 ? "0" : "") + String($0, radix: 16) }.joined()
    }

    private static func text(_ hex: String) -> String? {
        let digits = Array(hex)
        guard digits.count.isMultiple(of: 2) else { return nil }
        let bytes = stride(from: 0, to: digits.count, by: 2).map { UInt8(String(digits[$0...$0 + 1]), radix: 16) }
        guard !bytes.contains(nil) else { return nil }
        return String(bytes: bytes.compactMap { $0 }, encoding: .utf8)
    }
}

public enum PlaceState: Sendable, Equatable {
    case off
    case on(PlaceOwner)
    /// The place is turned off in the Mac's System Settings.
    case disabled(PlaceOwner)
    /// The place is still there, but nobody is signed in to it.
    case ended(PlaceOwner)
}

/// What became of a place that should go without losing a draft.
public enum Removal: Sendable, Equatable {
    /// It is gone. `drafts` is the folder with what the server may not have, if the system kept any.
    case removed(drafts: URL?)
    /// This system deletes the drafts with the place, so it is still there.
    case impossible
}

/// The places the system shows for this app.
public protocol SystemPlaces: Sendable {
    func identifiers() async throws -> [String]
    /// Adds the place, or renames it and lets it ask the server again.
    func add(_ identifier: String, name: String) async throws
    func remove(_ identifier: String) async throws
    /// Removes the place, and moves edits that the server does not have to a folder outside it.
    func removeKeepingDrafts(_ identifier: String) async throws -> Removal
    /// Whether an edit waits there that the server does not have.
    func hasDrafts(_ identifier: String) async throws -> Bool
    /// Whether the system shows it: a person can turn it off in the Mac's System Settings.
    func isAllowed(_ identifier: String) async throws -> Bool
    /// Lets the system ask the place what changed.
    func checkForChanges(_ identifier: String) async throws
}

/// Adds Stube to the system's files and takes it out again.
@available(macOS 14, *)
public actor PlaceKeeper {
    private let places: any SystemPlaces
    /// Each place has a sign-in of its own, so that one never shows the files of another.
    private let signIn: @Sendable (String) -> SignIn
    private let pause: Duration
    private let watch: Duration
    private let kept: @Sendable (URL) -> Void

    /// `pause` is how long a place stays after its sign-in ended, so that the system gets its
    /// answer first. `watch` is how long nothing may wait there before it goes: the system takes
    /// about three seconds to notice an edit. `kept` gets the folder of drafts that a removed
    /// place left behind.
    public init(
        places: any SystemPlaces, pause: Duration = .seconds(2), watch: Duration = .seconds(8),
        kept: @escaping @Sendable (URL) -> Void = { _ in },
        signIn: @escaping @Sendable (_ identifier: String) -> SignIn
    ) {
        self.places = places
        self.pause = pause
        self.watch = watch
        self.kept = kept
        self.signIn = signIn
    }

    /// Gives the extension its clients, and takes the place out once the server ended its
    /// sign-in. Works while Hub is closed.
    nonisolated func client(of identifier: String) -> @Sendable (_ fresh: Bool) async throws -> StubeClient {
        let signIn = signIn(identifier)
        return { fresh in
            do {
                return try await signIn.client(fresh: fresh)
            } catch SignInError.ended {
                Task {
                    try? await Task.sleep(for: self.pause)
                    // Nobody here can tell the person where drafts went, so Hub does that.
                    try? await self.tidy(movingDrafts: false)
                }
                throw SignInError.ended
            }
        }
    }

    /// The signed-in place, else one that is left over.
    public func state() async throws -> PlaceState {
        var state = PlaceState.off
        for identifier in try await places.identifiers() {
            guard let owner = PlaceOwner(identifier: identifier) else { continue }
            if try await signIn(identifier).isSignedIn() {
                return try await places.isAllowed(identifier) ? .on(owner) : .disabled(owner)
            }
            state = .ended(owner)
        }
        return state
    }

    /// Redeems the code first, so that a place never appears without a sign-in.
    public func turnOn(code: String, server: String, name: String, owner: PlaceOwner) async throws {
        let identifier = owner.identifier
        for other in try await places.identifiers() where other != identifier { try await end(other) }
        try await signIn(identifier).redeem(code, server: server)
        do {
            try await places.add(identifier, name: name)
        } catch {
            try? await signIn(identifier).end()
            throw error
        }
    }

    /// Ends every sign-in. Where the system would delete a draft with the place, that place stays.
    public func turnOff() async throws {
        for identifier in try await places.identifiers() { try await end(identifier) }
    }

    /// Nobody tells the device when somebody else changes a file, so Hub asks for a look.
    public func checkForChanges() async throws {
        for identifier in try await places.identifiers() where try await signIn(identifier).isSignedIn() {
            try await places.checkForChanges(identifier)
        }
    }

    /// Takes out what the server ended in the meantime.
    public func tidy() async throws { try await tidy(movingDrafts: true) }

    private func tidy(movingDrafts: Bool) async throws {
        for identifier in try await places.identifiers()
        where try await !signIn(identifier).isSignedIn() { try await end(identifier, movingDrafts: movingDrafts) }
    }

    private func findsDrafts(_ identifier: String) async throws -> Bool {
        let end = ContinuousClock.now + watch
        while true {
            if try await places.hasDrafts(identifier) { return true }
            guard ContinuousClock.now < end else { return false }
            try await Task.sleep(for: min(.milliseconds(500), watch / 4))
        }
    }

    private func end(_ identifier: String, movingDrafts: Bool = true) async throws {
        try await signIn(identifier).end()
        // Also where drafts can be moved: the system may keep only the edits it has noticed.
        let holdsDrafts = try await findsDrafts(identifier)
        if holdsDrafts && !movingDrafts { return }
        // Hub may have signed in again while the system looked for drafts.
        guard try await !signIn(identifier).isSignedIn() else { return }
        do {
            switch try await places.removeKeepingDrafts(identifier) {
            case .removed(let drafts): if let drafts { kept(drafts) }
            case .impossible: if !holdsDrafts { try await places.remove(identifier) }
            }
        } catch {
            // Hub and the extension may both take it out.
            if try await places.identifiers().contains(identifier) { throw error }
        }
    }
}
