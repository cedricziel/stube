import Foundation

/// The files and folders that the member wants to have on this device, by ID. Stube has to
/// remember them, because the system asks again for every item.
public struct KeptItems: Sendable {
    private let file: URL

    public init(file: URL) { self.file = file }

    /// Without the file nothing is kept, which costs a download later and loses nothing.
    var ids: Set<String> {
        (try? Data(contentsOf: file)).flatMap { try? JSONDecoder().decode(Set<String>.self, from: $0) } ?? []
    }

    func save(_ ids: Set<String>) throws {
        try FileManager.default.createDirectory(
            at: file.deletingLastPathComponent(), withIntermediateDirectories: true)
        try JSONEncoder().encode(ids.sorted()).write(to: file, options: .atomic)
    }
}
