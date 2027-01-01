import Foundation
import StubeAPI

/// Up to where the system knows the place: the change state of every space. Holds IDs and
/// states, never names, because the system stores it.
public struct PlaceAnchor: Sendable, Equatable {
    struct Space: Codable, Equatable {
        let root: String
        var state: String
    }

    private struct Stored: Codable {
        let format: Int
        let spaces: [String: Space]
        /// Missing in an anchor from before.
        let kept: Set<String>?
    }

    private static let format = 1

    /// By the ID of the space.
    var spaces: [String: Space]
    /// What the system knows to keep downloaded.
    var kept: Set<String>

    init(_ spaces: [FilesSpace], kept: Set<String> = []) {
        self.kept = kept
        self.spaces = Dictionary(uniqueKeysWithValues: spaces.map { ($0.id, Space(root: $0.root, state: $0.state)) })
    }

    /// Nil for data of another version of the app, which means that the system lists again.
    public init?(_ data: Data) {
        guard let stored = try? JSONDecoder().decode(Stored.self, from: data), stored.format == Self.format else {
            return nil
        }
        spaces = stored.spaces
        kept = stored.kept ?? []
    }

    public var data: Data {
        let encoder = JSONEncoder()
        encoder.outputFormatting = .sortedKeys
        // Strings and one number always encode.
        return (try? encoder.encode(Stored(format: Self.format, spaces: spaces, kept: kept))) ?? Data()
    }
}
