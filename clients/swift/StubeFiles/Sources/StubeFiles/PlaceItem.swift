import Foundation
import StubeAPI

/// A file or folder as the Files app and Finder show it.
public struct PlaceItem: Sendable, Equatable {
    public enum Kind: Sendable { case folder, file }

    /// The global ID, which a rename or move keeps. A space has the ID of its root folder.
    public let id: String
    /// Nil at the top level, which holds the spaces.
    public let parent: String?
    public let name: String
    public let kind: Kind
    /// A space can be opened, but only Hub renames or deletes it.
    public let isSpace: Bool
    /// Whether it lies in the trash of its space. Then it has no `parent`.
    public let isTrashed: Bool
    /// Whether the member may change it. The server decides again on every change.
    public let canEdit: Bool
    public let size: Int64?
    public let mediaType: String?
    public let created: Date?
    public let modified: Date?
    /// Changes with the bytes.
    public let contentVersion: Int64
    /// Changes with the name, the folder and everything else about the item.
    public let version: Int64
    let blake3: String?
    /// Whether the member wants it on this device at all times. What a kept folder holds doesn't
    /// say so itself.
    var isKept = false

    /// Tells the system whether to show the item anew. Short, because the system takes at most
    /// 128 bytes, and the same after a restart. Also holds what `init(id:…)` reads back.
    public var metadataVersion: String { serverVersion + (isKept ? Self.keptMark : "") }

    private static let keptMark = "_keep"

    private var serverVersion: String {
        guard isSpace else {
            let times = [created, modified].map {
                $0.map { String(Int64(($0.timeIntervalSince1970 * 1000).rounded())) } ?? ""
            }
            return "\(version)_\(canEdit)_\(times[0])_\(times[1])_\(size.map(String.init) ?? "")"
                + (isTrashed ? "_trash" : "")
        }
        // A space has no version, so its name stands for it (FNV-1a).
        let hash = name.utf8.reduce(0xcbf2_9ce4_8422_2325 as UInt64) { ($0 ^ UInt64($1)) &* 0x100_0000_01b3 }
        return "\(String(hash, radix: 16))_\(canEdit)"
    }

    /// The version in a `metadataVersion`. A space has none, and gives a wrong one or nil.
    static func version(from metadataVersion: String) -> Int64? {
        metadataVersion.split(separator: "_").first.flatMap { Int64($0) }
    }

    /// Whether a `metadataVersion` is of an item in the trash.
    static func isTrashed(metadataVersion: String) -> Bool { metadataVersion.hasSuffix("_trash") }

    /// The item as the device knows it, without asking the server: all but its media type is in
    /// the versions. Nil when they are not from here.
    init?(id: String, parent: String?, name: String, contentVersion: String, metadataVersion: String) {
        isKept = metadataVersion.hasSuffix(Self.keptMark)
        let metadataVersion = isKept ? String(metadataVersion.dropLast(Self.keptMark.count)) : metadataVersion
        let parts = metadataVersion.split(separator: "_", omittingEmptySubsequences: false).map(String.init)
        guard let content = Int64(contentVersion), [2, 5, 6].contains(parts.count) else { return nil }
        isSpace = parts.count == 2
        isTrashed = Self.isTrashed(metadataVersion: metadataVersion)
        guard let row = isSpace ? 0 : Int64(parts[0]) else { return nil }
        func time(_ text: String) -> Date? { Int64(text).map { Date(timeIntervalSince1970: Double($0) / 1000) } }
        self.id = id
        self.parent = parent
        self.name = name
        kind = id.contains(":folder:") ? .folder : .file
        canEdit = parts[1] == "true"
        size = isSpace ? nil : Int64(parts[4])
        mediaType = nil
        created = isSpace ? nil : time(parts[2])
        modified = isSpace ? nil : time(parts[3])
        self.contentVersion = content
        version = row
        blake3 = nil
    }

    init(_ space: FilesSpace, homeName: String) {
        id = space.root
        parent = nil
        name = space.name ?? homeName
        kind = .folder
        isSpace = true
        isTrashed = false
        canEdit = space.mayEdit
        size = nil
        mediaType = nil
        created = nil
        modified = nil
        contentVersion = 0
        version = 0
        blake3 = nil
    }

    init(_ node: FilesNode, parent: String, canEdit: Bool) {
        id = node.id
        self.parent = parent
        name = node.name
        kind = node.kind == "folder" ? .folder : .file
        isSpace = false
        isTrashed = false
        self.canEdit = canEdit
        size = node.size
        mediaType = node.mediaType
        created = date(node.createdAt)
        modified = date(node.modifiedAt)
        contentVersion = node.contentVersion
        version = node.version
        blake3 = node.blake3
    }

    init(_ item: FilesTrashItem, canEdit: Bool) {
        id = item.id
        parent = nil
        name = item.name
        kind = item.kind == "folder" ? .folder : .file
        isSpace = false
        isTrashed = true
        self.canEdit = canEdit
        size = item.size
        mediaType = item.mediaType
        created = date(item.createdAt)
        modified = date(item.modifiedAt)
        contentVersion = item.contentVersion
        version = item.version
        blake3 = item.blake3
    }
}

extension FilesSpace {
    /// An older server does not say. Then the server refuses what is not allowed.
    var mayEdit: Bool { canEdit ?? true }
}

/// Reads an RFC 3339 time with any number of digits after the second.
private func date(_ text: String) -> Date? {
    guard let point = text.firstIndex(of: ".") else { return try? Date(text, strategy: .iso8601) }
    let fraction = text[point...].dropFirst().prefix { $0.isNumber }
    let whole = String(text[..<point] + text[fraction.endIndex...])
    return (try? Date(whole, strategy: .iso8601))?.addingTimeInterval(Double("0.\(fraction)") ?? 0)
}
