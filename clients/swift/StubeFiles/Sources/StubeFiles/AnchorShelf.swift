import Foundation

/// Where the place with this identifier keeps its own files below `base`. The IDs in it are long
/// and a name holds at most 255 bytes, so a long identifier becomes folders inside each other.
func placeFolder(_ identifier: String, in base: URL) -> URL {
    var folder = base
    var rest = identifier[...]
    while !rest.isEmpty {
        folder.appendPathComponent(String(rest.prefix(200)))
        rest = rest.dropFirst(200)
    }
    return folder
}

/// Keeps anchors in files and gives the system a short token for each, because the system
/// takes an anchor of more than 500 bytes for expired. A token without a file is expired too,
/// so losing the files only costs another listing.
public struct AnchorShelf: Sendable {
    /// The system may go back to an anchor it stored before a restart.
    static let kept = 20

    private let directory: URL

    public init(directory: URL) { self.directory = directory }

    public func token(for anchor: PlaceAnchor) throws -> Data {
        let files = files()
        let data = anchor.data
        if let last = files.last, (try? Data(contentsOf: last)) == data {
            return Data(last.lastPathComponent.utf8)
        }
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let number = files.last.flatMap { Self.number(of: $0.lastPathComponent) } ?? 0
        // Numbered, so that the order does not depend on the clock.
        let name = "\(number + 1)-\(UUID().uuidString)"
        try data.write(to: directory.appendingPathComponent(name), options: .atomic)
        for old in files.dropLast(Self.kept - 1) { try? FileManager.default.removeItem(at: old) }
        return Data(name.utf8)
    }

    /// Nil when the system has to list again.
    public func anchor(for token: Data) -> PlaceAnchor? {
        let name = String(decoding: token, as: UTF8.self)
        guard Self.number(of: name) != nil else { return nil }
        return (try? Data(contentsOf: directory.appendingPathComponent(name))).flatMap(PlaceAnchor.init)
    }

    /// Where the system left off. Calls an anchor expired only when there is a new one to have:
    /// the system then lists again at once, which would never end without one.
    @available(macOS 14, *)
    func anchor(for token: Data, in place: FilesPlace) async throws -> PlaceAnchor {
        if let known = anchor(for: token) { return known }
        _ = try await self.token(for: place.anchor())
        throw PlaceError.expired
    }

    /// Oldest first.
    private func files() -> [URL] {
        let all = (try? FileManager.default.contentsOfDirectory(at: directory, includingPropertiesForKeys: nil)) ?? []
        return all.compactMap { file in Self.number(of: file.lastPathComponent).map { ($0, file) } }
            .sorted { $0.0 < $1.0 }.map(\.1)
    }

    private static func number(of name: String) -> Int? {
        let parts = name.split(separator: "-", maxSplits: 1)
        guard parts.count == 2, UUID(uuidString: String(parts[1])) != nil else { return nil }
        return Int(parts[0])
    }
}
