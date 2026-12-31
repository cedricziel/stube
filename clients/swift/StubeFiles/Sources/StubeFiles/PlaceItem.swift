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

    /// Tells the system whether to show the item anew. Short, because the system takes at most
    /// 128 bytes, and the same after a restart.
    public var metadataVersion: String {
        guard isSpace else { return "\(version)-\(canEdit)" }
        // A space has no version, so its name stands for it (FNV-1a).
        let hash = name.utf8.reduce(0xcbf2_9ce4_8422_2325 as UInt64) { ($0 ^ UInt64($1)) &* 0x100_0000_01b3 }
        return "\(String(hash, radix: 16))-\(canEdit)"
    }

    /// The version in a `metadataVersion`. A space has none, and gives a wrong one or nil.
    static func version(from metadataVersion: String) -> Int64? {
        metadataVersion.split(separator: "-").first.flatMap { Int64($0) }
    }

    init(_ space: FilesSpace, homeName: String) {
        id = space.root
        parent = nil
        name = space.name ?? homeName
        kind = .folder
        isSpace = true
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
        self.canEdit = canEdit
        size = node.size
        mediaType = node.mediaType
        created = date(node.createdAt)
        modified = date(node.modifiedAt)
        contentVersion = node.contentVersion
        version = node.version
        blake3 = node.blake3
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
