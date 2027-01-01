import Foundation
import StubeAPI

/// Where the listing of the trash goes on.
public struct TrashCursor: Sendable {
    let space: String
    let page: String?
}

/// The trash of all spaces, as one. Each function may be repeated after any error.
@available(macOS 14, *)
extension FilesPlace {
    /// Part of the trash. `next` asks for the rest.
    public func trashed(after cursor: TrashCursor?) async throws -> (items: [PlaceItem], next: TrashCursor?) {
        let known = try await readSpaces()
        let start = cursor.map { cursor in known.firstIndex { $0.id == cursor.space } } ?? 0
        guard let start, start < known.count else { return ([], nil) }
        let after = start + 1 < known.count ? TrashCursor(space: known[start + 1].id, page: nil) : nil
        do {
            let page = try await trash(of: known[start], after: cursor?.page)
            return (page.items, page.next.map { TrashCursor(space: known[start].id, page: $0) } ?? after)
        } catch PlaceError.gone {
            // The space was lost just now.
            return ([], after)
        }
    }

    /// The item, also when it lies in the trash.
    public func itemOrTrashed(_ id: String) async throws -> PlaceItem {
        do {
            return try await item(id)
        } catch PlaceError.gone {
            guard let found = try await find(inTrash: id) else { throw PlaceError.gone }
            return found
        }
    }

    /// Moves the item to the trash, or deletes it for good when `known`, the metadata version the
    /// device has of it, says that it lies there. Never decided by where it lies now: the system
    /// repeats a deletion whose answer was lost, and the first one may have moved it there.
    public func delete(_ id: String, known: String, withContents: Bool) async throws {
        if PlaceItem.isTrashed(metadataVersion: known) {
            try await deleteForGood(id)
        } else {
            try await trash(id, withContents: withContents)
        }
    }

    /// Deletes something in the trash for good. Refuses what somebody restored.
    func deleteForGood(_ id: String) async throws {
        try await saving {
            do {
                try await ask { try await $0.deleteTrashNode(id: Self.local(id), key: UUID().uuidString) }
            } catch PlaceError.gone {
                if (try? await item(id)) != nil { throw PlaceError.refused(status: 404) }
            }
        }
    }

    /// Takes an item out of the trash into `folder`. Without one it stays as it is, because its
    /// name cannot change there. Nil when it is not in the trash.
    func restore(_ id: String, name: String?, folder: String?) async throws -> PlaceItem? {
        guard let found = try await find(inTrash: id) else { return nil }
        guard let folder else { return found }
        let node = try await ask {
            try await $0.restoreNode(
                id: Self.local(id), body: FilesRestoreNode(onConflict: "rename", parent: folder),
                key: UUID().uuidString)
        }
        guard let name, name != found.name else { return try await shown(node) }
        return try await change(id, base: node.version, name: name, folder: nil)
    }

    /// Those of `ids` that went to the trash of `space` lately. One that is older is missing,
    /// and appears when somebody opens the trash.
    func latest(_ ids: Set<String>, inTrashOf space: FilesSpace) async throws -> [PlaceItem] {
        guard !ids.isEmpty else { return [] }
        return try await trash(of: space, after: nil).items.filter { ids.contains($0.id) }
    }

    private func find(inTrash id: String) async throws -> PlaceItem? {
        var cursor: TrashCursor?
        repeat {
            let page = try await trashed(after: cursor)
            if let found = page.items.first(where: { $0.id == id }) { return found }
            cursor = page.next
        } while cursor != nil
        return nil
    }

    private func trash(of space: FilesSpace, after cursor: String?) async throws -> PlacePage {
        let page = try await ask { try await $0.listTrash(id: space.id, cursor: cursor, limit: 200) }
        return PlacePage(items: page.items.map { PlaceItem($0, canEdit: space.mayEdit) }, next: page.nextCursor)
    }
}
