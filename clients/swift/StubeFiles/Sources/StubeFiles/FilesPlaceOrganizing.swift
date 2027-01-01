import Foundation
import StubeAPI

/// Folders, names and the trash. Each function may be repeated after any error.
@available(macOS 14, *)
extension FilesPlace {
    /// Adds a folder. When something has the name, the answer has a number in its name, or with
    /// `adopting` is the folder that has it. `id` names the request.
    public func addFolder(
        named name: String, to folder: String, draft id: String, adopting: Bool = false
    ) async throws -> PlaceItem {
        var number = 0
        while true {
            let some = number == 0 ? name : "\(name) (\(number))"
            do {
                return try await saving {
                    let node = try await ask(under: Self.key("folder", id, folder, some)) { client, key in
                        try await client.createFolder(body: FilesNewFolder(name: some, parent: folder), key: key)
                    }
                    return try await shown(node)
                }
            } catch PlaceError.nameTaken(let other) {
                if adopting, other.kind == .folder { return other }
                guard number < 100 else { throw PlaceError.refused(status: 409) }
                number += 1
            }
        }
    }

    /// Renames or moves the item that had the version `base`. When it changed since, it stays as
    /// the server has it, because nothing but a name is lost. A taken name gets a number.
    /// An item in the trash is restored into `folder`.
    public func change(_ id: String, base: Int64, name: String?, folder: String?) async throws -> PlaceItem {
        try await saving {
            try await refuseSpace(id)
            do {
                let node = try await ask {
                    try await $0.updateNode(
                        id: Self.local(id), body: FilesPatchNode(name: name, onConflict: "rename", parent: folder),
                        key: UUID().uuidString,
                        ifMatch: "\"\(base)\"")
                }
                return try await shown(node)
            } catch let error as StubeResponseError where error.status == 412 {
                return try await item(id)
            } catch PlaceError.gone {
                guard let item = try await restore(id, name: name, folder: folder) else { throw PlaceError.gone }
                return item
            }
        }
    }

    /// Moves the item to the trash of its space, never further. It may be there already.
    /// Without `withContents`, a folder has to be empty.
    public func trash(_ id: String, withContents: Bool) async throws {
        try await saving {
            try await refuseSpace(id)
            do {
                if !withContents, id.contains(":folder:"),
                    try await !children(of: id, after: nil).items.isEmpty
                {
                    throw PlaceError.notEmpty
                }
                try await ask { try await $0.trashNode(id: Self.local(id), key: UUID().uuidString) }
            } catch PlaceError.gone {}
        }
    }

    /// Only Hub changes a space. The server would refuse its root too.
    private func refuseSpace(_ id: String) async throws {
        if try await topLevel().contains(where: { $0.id == id }) { throw PlaceError.refused(status: 403) }
    }
}
