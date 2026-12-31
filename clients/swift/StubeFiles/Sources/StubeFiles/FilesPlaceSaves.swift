import Foundation
import StubeAPI

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

/// What became of a changed file.
public struct SavedFile: Sendable, Equatable {
    /// The file as the server has it now.
    public let item: PlaceItem
    /// Somebody else changed it first: it holds their version, and the draft lies beside it.
    public let isStale: Bool
}

/// Saving. Each function may be repeated after any error, also in a new process, and then changes
/// nothing twice. A draft reaches the server or the function throws: the caller keeps it then.
extension FilesPlace {
    /// Adds `draft` to a folder. A file of that name with the same bytes is the answer as it is,
    /// one with others throws `PlaceError.nameTaken`. `id` names the draft while its name changes.
    public func add(
        _ draft: URL, named name: String, to folder: String, draft id: String,
        sent: @escaping @Sendable (Int64) -> Void = { _ in }
    ) async throws -> PlaceItem {
        try await saving {
            let node = try await attach(draft, key: Self.key("add", id), sent: sent) { blob in
                // A repeat finds the file by its bytes, so it needs no key of its own.
                try await self.ask {
                    try await $0.createFile(
                        body: FilesNewFile(blob: blob, name: name, onConflict: "fail", parent: folder, skipSame: true),
                        key: UUID().uuidString)
                }
            }
            return try await shown(node)
        }
    }

    /// Replaces the content of the file `id` that had the content version `base` when the draft
    /// was started. `name` and `folder` say where the draft goes when the file is gone: then it
    /// lies there, and `PlaceError.gone` is thrown.
    public func replace(
        _ id: String, with draft: URL, base: Int64, named name: String, in folder: String,
        sent: @escaping @Sendable (Int64) -> Void = { _ in }
    ) async throws -> SavedFile {
        try await saving {
            let known = Self.key("replace", id, "\(base)")
            return try await attach(draft, key: known, sent: sent) { blob in
                let key = Self.key(known, blob)
                do {
                    let node = try await self.ask {
                        try await $0.replaceFileContent(
                            id: Self.local(id), body: ReplaceFileContentBody(blob: blob), key: key,
                            ifMatch: "\"\(base)\"")
                    }
                    return SavedFile(item: try await self.shown(node), isStale: false)
                } catch let error as StubeResponseError where error.status == 412 {
                    let current = try await self.item(id)
                    // An earlier try arrived, and the server has forgotten its key.
                    if current.blake3 == blob { return SavedFile(item: current, isStale: false) }
                    try await self.keepBeside(blob, named: current.name, in: current.parent ?? folder, key: key)
                    return SavedFile(item: current, isStale: true)
                }
            } whenGone: { blob in
                do {
                    try await self.keepBeside(blob, named: name, in: folder, key: Self.key(known, blob))
                } catch PlaceError.gone {
                    throw PlaceError.refused(status: 404)
                }
                throw PlaceError.gone
            }
        }
    }

    /// Files that only matter to the device: what the system, office apps and safe saves leave.
    public static func staysLocal(_ name: String) -> Bool {
        name == ".DS_Store" || name == ".localized" || name == "Icon\r" || name.hasPrefix("._") || name.hasPrefix("~$")
            || name.hasPrefix(".~lock.") || name.hasPrefix("~") && name.hasSuffix(".tmp") || name.contains(".sb-")
    }

    /// `name` with `label` before its ending, within the 255 bytes a name may have.
    static func name(_ name: String, labelled label: String) -> String {
        let label = " (\(label.replacing(/[\/:]/, with: "-")))"
        var stem = Substring(name)
        var ending = Substring()
        if let dot = name.lastIndex(of: "."), dot != name.startIndex {
            stem = name[..<dot]
            ending = name[dot...]
        }
        while !stem.isEmpty, stem.utf8.count + label.utf8.count + ending.utf8.count > 255 { stem.removeLast() }
        return stem + label + ending
    }

    /// Adds the draft beside the file it was started from, under a name of its own.
    private func keepBeside(_ blob: String, named name: String, in folder: String, key: String) async throws {
        let copy = Self.name(name, labelled: draftLabel)
        _ = try await ask {
            try await $0.createFile(
                body: FilesNewFile(blob: blob, name: copy, onConflict: "rename", parent: folder, skipSame: true),
                key: Self.key("copy", key, folder, copy))
        }
    }

    /// Uploads `draft` and hands its hash to `use`. `whenGone` is asked when what `use` needs does
    /// not exist, also not for bytes that were just sent.
    private func attach<Answer: Sendable>(
        _ draft: URL, key: String, sent: @escaping @Sendable (Int64) -> Void,
        use: (String) async throws -> Answer,
        whenGone: (String) async throws -> Answer = { _ in throw PlaceError.gone }
    ) async throws -> Answer {
        let content = try Content(draft, digest: digest)
        let first = try await upload(content, key: Self.key(key, content.name), sent: sent)
        do {
            return try await use(first.blob)
        } catch PlaceError.gone where first.wasThere {
            // The server drops bytes that nobody used for a while, but still knows the upload.
            let again = try await upload(content, key: UUID().uuidString, sent: sent)
            do { return try await use(again.blob) } catch PlaceError.gone { return try await whenGone(again.blob) }
        } catch PlaceError.gone {
            return try await whenGone(first.blob)
        }
    }

    /// Sends what the server does not hold yet. `wasThere` says that it held everything.
    private func upload(
        _ content: Content, key: String, sent: @escaping @Sendable (Int64) -> Void
    ) async throws -> (blob: String, wasThere: Bool) {
        do {
            return try await send(content, key: key, sent: sent)
        } catch let error where Self.isSpent(error) {
            // The upload expired or failed, and its key would only repeat that.
            return try await send(content, key: UUID().uuidString, sent: sent)
        }
    }

    private static func isSpent(_ error: any Error) -> Bool {
        switch error {
        case PlaceError.gone: true
        case let error as StubeResponseError: [400, 409, 422, 507].contains(error.status)
        default: false
        }
    }

    private func send(
        _ content: Content, key: String, sent: @escaping @Sendable (Int64) -> Void
    ) async throws -> (blob: String, wasThere: Bool) {
        var state = try await ask {
            try await $0.createUpload(length: content.length, sha256: content.sha256, key: key)
        }
        if case .complete(let blob) = state { return (blob, true) }
        let file = try FileHandle(forReadingFrom: content.file)
        defer { try? file.close() }
        var tries = 3
        while case .open(let id, let offset) = state {
            try Task.checkCancellation()
            sent(offset)
            try file.seek(toOffset: UInt64(offset))
            let bytes = try file.read(upToCount: part) ?? Data()
            let last = offset + Int64(bytes.count) == content.length
            do {
                state = try await ask { try await $0.appendUpload(id: id, offset: offset, bytes: bytes, last: last) }
                tries = 3
            } catch let error where Self.mayHaveArrived(error) && tries > 0 {
                tries -= 1
                state = try await ask { try await $0.uploadState(id: id) }
            }
        }
        sent(content.length)
        guard case .complete(let blob) = state else { throw URLError(.badServerResponse) }
        return (blob, false)
    }

    private static func mayHaveArrived(_ error: any Error) -> Bool {
        switch error {
        case let error as URLError: error.code != .cancelled
        case let error as StubeResponseError:
            error.status == 409 || (500..<600).contains(error.status) && error.status != 507
        default: false
        }
    }

    private func shown(_ node: FilesNode) async throws -> PlaceItem {
        guard let item = try await items([node]).first else { throw PlaceError.gone }
        return item
    }

    /// Tells what the server refuses for good from what is worth another try.
    private func saving<Answer: Sendable>(_ work: () async throws -> Answer) async throws -> Answer {
        do {
            return try await work()
        } catch let error as StubeResponseError {
            if error.status == 409, let other = error.problem?.existing {
                throw PlaceError.nameTaken(try await item(other))
            }
            if error.status == 507 { throw PlaceError.full }
            guard (400..<500).contains(error.status), ![408, 409, 425, 429].contains(error.status) else { throw error }
            throw PlaceError.refused(status: error.status)
        }
    }

    /// A key made of `parts`, the same in every process (FNV-1a, once in each direction).
    private static func key(_ parts: String...) -> String {
        let bytes = Array(parts.joined(separator: "\n").utf8)
        func hash(_ bytes: some Sequence<UInt8>) -> String {
            String(bytes.reduce(0xcbf2_9ce4_8422_2325 as UInt64) { ($0 ^ UInt64($1)) &* 0x100_0000_01b3 }, radix: 16)
        }
        return "files-\(hash(bytes))-\(hash(bytes.reversed()))"
    }
}

/// The bytes to send. The system hands over a copy that nobody changes.
private struct Content {
    let file: URL
    let length: Int64
    let sha256: Data
    var name: String { sha256.base64EncodedString() }

    init(_ file: URL, digest: Digest) throws {
        self.file = file
        let size = try FileManager.default.attributesOfItem(atPath: file.path)[.size] as? NSNumber
        length = size?.int64Value ?? 0
        sha256 = try digest(file)
    }
}
