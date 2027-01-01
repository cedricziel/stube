import Foundation
import StubeAPI

#if canImport(CryptoKit)
    import CryptoKit
#endif

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

/// Why the place cannot answer, beside an error of the connection or the server.
public enum PlaceError: Error, Equatable {
    /// Another file or folder has the name. Never told to the system, which would rename that one.
    case nameTaken(PlaceItem)
    /// The server will not take the draft, however often it is asked.
    case refused(status: Int)
    /// No room is left for the member.
    case full
    /// The folder holds something, which the caller did not expect.
    case notEmpty
    /// It does not exist, or the member may not view it. The server does not say which.
    case gone
    /// The anchor is too old, or what the member may view changed: the system has to list again.
    case expired
}

/// Part of a folder. `next` asks for the rest.
public struct PlacePage: Sendable {
    public let items: [PlaceItem]
    public let next: String?
}

/// What changed since an anchor. With `more`, the rest follows from the new `anchor`.
public struct PlaceChanges: Sendable {
    public let updated: [PlaceItem]
    public let deleted: [String]
    public let anchor: PlaceAnchor
    public let more: Bool
}

typealias Fetch =
    @Sendable (StubeClient, URLRequest, @escaping @Sendable (URLSessionTask) -> Void) async throws -> URL
typealias Digest = @Sendable (URL) throws -> Data

/// Answers what the Files app and Finder ask about a household's files. Keeps no index: the
/// system stores the items, and the server is asked each time.
@available(macOS 14, *)
public actor FilesPlace {
    /// The most IDs the server takes at once.
    private static let batch = 100

    private let homeName: String
    private let client: @Sendable (_ fresh: Bool) async throws -> StubeClient
    let fetch: Fetch
    /// How long the server wants to be left alone while it makes a preview.
    let wait: Duration
    let draftLabel: String
    let digest: Digest
    /// How many bytes one request sends. The system gives an extension little memory.
    let part: Int
    private var spaces: [FilesSpace] = []
    private let kept: KeptItems?

    #if canImport(CryptoKit)
        /// `client` is asked before every request, and for a `fresh` one after the server refused
        /// its token. Pass `SignIn.client(fresh:)`. `draftLabel` names a draft that is saved beside
        /// its file, such as "edited on Anna's Mac".
        public init(
            homeName: String, draftLabel: String, kept: KeptItems,
            client: @escaping @Sendable (_ fresh: Bool) async throws -> StubeClient
        ) {
            self.init(
                homeName: homeName, draftLabel: draftLabel, kept: kept, client: client,
                fetch: { try await $0.download($1, started: $2) }, digest: sha256)
        }
    #endif

    /// Tests replace `fetch` and `digest`, because Foundation on Linux cannot download from a
    /// `URLProtocol` and has no SHA-256.
    init(
        homeName: String, draftLabel: String = "", kept: KeptItems? = nil,
        client: @escaping @Sendable (_ fresh: Bool) async throws -> StubeClient,
        fetch: @escaping Fetch = { try await $0.download($1, started: $2) },
        digest: @escaping Digest = { _ in throw CocoaError(.featureUnsupported) }, part: Int = 4 << 20,
        wait: Duration = .seconds(3)
    ) {
        self.kept = kept
        self.wait = wait
        self.draftLabel = draftLabel
        self.digest = digest
        self.part = part
        self.homeName = homeName
        self.client = client
        self.fetch = fetch
    }

    public func topLevel() async throws -> [PlaceItem] {
        shown(try await readSpaces())
    }

    /// Keeps the items downloaded on this device, or no longer. The system learns of it from
    /// `changes(since:)`.
    func keep(_ ids: [String], _ keep: Bool) throws {
        guard let kept else { throw CocoaError(.featureUnsupported) }
        try kept.save(keep ? kept.ids.union(ids) : kept.ids.subtracting(ids))
    }

    private func shown(_ spaces: [FilesSpace]) -> [PlaceItem] {
        marked(spaces.map { PlaceItem($0, homeName: homeName) })
    }

    private func marked(_ items: [PlaceItem]) -> [PlaceItem] {
        guard let ids = kept?.ids, !ids.isEmpty else { return items }
        return items.map { item in
            var item = item
            item.isKept = ids.contains(item.id)
            return item
        }
    }

    public func children(of folder: String, after cursor: String?) async throws -> PlacePage {
        let page = try await ask {
            try await $0.listFolderChildren(id: Self.local(folder), cursor: cursor, limit: 200)
        }
        return PlacePage(items: try await items(page.items), next: page.nextCursor)
    }

    public func item(_ id: String) async throws -> PlaceItem {
        guard let item = try await find([id]).first else { throw PlaceError.gone }
        return item
    }

    /// The file's bytes and the item they belong to. The file belongs to the caller.
    public func download(
        _ id: String, started: @escaping @Sendable (URLSessionTask) -> Void = { _ in }
    ) async throws -> (file: URL, item: PlaceItem) {
        var tries = 3
        while true {
            let item = try await item(id)
            guard item.kind == .file else { throw PlaceError.gone }
            do {
                let file = try await ask { [fetch] client in
                    var request = try client.downloadFileRequest(id: Self.local(id))
                    // Otherwise a save in between would file the new bytes under the old version.
                    request.setValue("\"\(item.contentVersion)\"", forHTTPHeaderField: "If-Match")
                    return try await fetch(client, request, started)
                }
                return (file, item)
            } catch let error as StubeResponseError where error.status == 412 && tries > 1 {
                tries -= 1
            }
        }
    }

    /// Where the place stands now. Changes from here on come from `changes(since:)`.
    public func anchor() async throws -> PlaceAnchor {
        PlaceAnchor(try await readSpaces(), kept: kept?.ids ?? [])
    }

    /// Reads one page of changes of every space.
    public func changes(since anchor: PlaceAnchor) async throws -> PlaceChanges {
        let current = try await readSpaces()
        // A new space starts at its current state, because the system lists it when it is opened.
        let keptNow = kept?.ids ?? []
        var next = PlaceAnchor(current, kept: keptNow)
        let lost = anchor.spaces.filter { next.spaces[$0.key] == nil }.map(\.value.root)
        var changed = anchor.kept.symmetricDifference(keptNow)
        var destroyed: [(FilesSpace, Set<String>)] = []
        var more = false
        // Each is asked: the server writes a state differently every time, so two that differ
        // do not mean that something changed.
        for space in current {
            guard let known = anchor.spaces[space.id] else { continue }
            let page = try await changes(of: space.id, since: known.state)
            let ids = page.created + page.updated + page.destroyed
            // The old state stays when nothing happened, so that the anchor stays the same too.
            next.spaces[space.id]?.state = ids.isEmpty && !page.hasMore ? known.state : page.newState
            changed.formUnion(ids)
            destroyed.append((space, Set(page.destroyed)))
            more = more || page.hasMore
        }
        // A file that moved to another space counts as destroyed in its old one.
        let ids = changed.subtracting(current.map(\.root)).sorted()
        var found = try await find(ids)
        let missing = Set(ids).subtracting(found.map(\.id))
        for (space, ids) in destroyed { found += try await latest(ids.intersection(missing), inTrashOf: space) }
        let deleted = lost + missing.subtracting(found.map(\.id)).sorted()
        if !keptNow.isDisjoint(with: deleted) {
            next.kept.subtract(deleted)
            try keep(deleted, false)
        }
        // Always all spaces, because no change state tells of a new name.
        return PlaceChanges(updated: shown(current) + found, deleted: deleted, anchor: next, more: more)
    }

    private func changes(of space: String, since state: String) async throws -> FilesChanges {
        do {
            return try await ask { try await $0.listSpaceChanges(id: space, since: state) }
        } catch let error as StubeResponseError where error.status == 410 {
            throw PlaceError.expired
        } catch PlaceError.gone {
            // Lost since it was listed. The next request leaves it out.
            throw PlaceError.expired
        }
    }

    /// Those of `ids` that the member may view and the place shows.
    private func find(_ ids: [String]) async throws -> [PlaceItem] {
        var found: [FilesNode] = []
        for start in stride(from: 0, to: ids.count, by: Self.batch) {
            let some = Array(ids[start..<min(start + Self.batch, ids.count)])
            found += try await ask { try await $0.batchStatNodes(body: FilesNodeIds(ids: some)) }.items
        }
        return try await items(found)
    }

    /// Leaves out mounted files, whose bytes the server does not hand out, and folders that
    /// were shared alone, because they lie in no space the member can open.
    func items(_ nodes: [FilesNode]) async throws -> [PlaceItem] {
        let nodes = nodes.filter { $0.origin == "managed" }
        if nodes.contains(where: { node in !spaces.contains { $0.id == node.space } }) { _ = try await readSpaces() }
        return marked(nodes.compactMap { node in
            guard let space = spaces.first(where: { $0.id == node.space }) else { return nil }
            if node.id == space.root { return PlaceItem(space, homeName: homeName) }
            return node.parent.map { PlaceItem(node, parent: $0, canEdit: space.mayEdit) }
        })
    }

    func readSpaces() async throws -> [FilesSpace] {
        spaces = try await ask { try await $0.listSpaces() }.items
        return spaces
    }

    func ask<Answer: Sendable>(
        _ question: @Sendable (StubeClient) async throws -> Answer
    ) async throws -> Answer {
        do {
            do {
                return try await question(client(false))
            } catch let error as StubeResponseError where error.status == 401 {
                return try await question(client(true))
            }
        } catch let error as StubeResponseError {
            switch error.status {
            case 401: throw SignInError.ended
            case 404: throw PlaceError.gone
            default: throw error
            }
        }
    }

    /// The UUID of a global ID, which the paths of the Files API take.
    static func local(_ id: String) -> String {
        id.split(separator: ":").last.map(String.init) ?? id
    }
}

#if canImport(CryptoKit)
    private let sha256: Digest = { url in
        let file = try FileHandle(forReadingFrom: url)
        defer { try? file.close() }
        var hash = SHA256()
        while try autoreleasepool(invoking: {
            guard let bytes = try file.read(upToCount: 1 << 20), !bytes.isEmpty else { return false }
            hash.update(data: bytes)
            return true
        }) {}
        return Data(hash.finalize())
    }
#endif
