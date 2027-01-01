#if canImport(FileProvider)
    import FileProvider
    import UniformTypeIdentifiers

    /// What the system stores about an item.
    class ProviderItem: NSObject, NSFileProviderItem {
        private let item: PlaceItem

        init(_ item: PlaceItem) { self.item = item }

        var itemIdentifier: NSFileProviderItemIdentifier { NSFileProviderItemIdentifier(item.id) }
        var parentItemIdentifier: NSFileProviderItemIdentifier {
            if item.isTrashed { return .trashContainer }
            return item.parent.map { NSFileProviderItemIdentifier($0) } ?? .rootContainer
        }
        var filename: String { item.name }
        var contentType: UTType {
            if item.kind == .folder { return .folder }
            let ending = (item.name as NSString).pathExtension
            return UTType(filenameExtension: ending) ?? item.mediaType.flatMap { UTType(mimeType: $0) } ?? .data
        }
        var capabilities: NSFileProviderItemCapabilities {
            var allowed: NSFileProviderItemCapabilities = .allowsReading
            if item.isTrashed {
                // The server lists nothing in a folder there, and takes no change but out of it. The
                // system offers to recover only what may be trashed.
                return item.canEdit
                    ? [.allowsReading, .allowsReparenting, .allowsTrashing, .allowsDeleting] : allowed
            }
            if item.kind == .folder { allowed.insert(.allowsContentEnumerating) }
            if item.canEdit {
                // On a folder it allows adding to it.
                allowed.insert(.allowsWriting)
                if !item.isSpace {
                    allowed.formUnion([.allowsRenaming, .allowsReparenting, .allowsTrashing, .allowsDeleting])
                }
            }
            #if targetEnvironment(simulator)
                // The simulator hides items that cannot be written. The server still refuses it.
                allowed.insert(.allowsWriting)
            #endif
            return allowed
        }
        var itemVersion: NSFileProviderItemVersion {
            NSFileProviderItemVersion(
                contentVersion: Data("\(item.contentVersion)".utf8), metadataVersion: Data(item.metadataVersion.utf8))
        }
        var documentSize: NSNumber? { item.size.map { NSNumber(value: $0) } }
        var creationDate: Date? { item.created }
        var contentModificationDate: Date? { item.modified }
        /// Read by the rules for Finder's menu in the Mac extension's `Info.plist`.
        var userInfo: [AnyHashable: Any]? {
            ["opensInHub": !item.isTrashed, "canKeep": !item.isTrashed && !item.isKept, "isKept": item.isKept]
        }
        #if os(macOS)
            /// The system passes a folder's policy on to everything in it.
            @available(macOS 13, *)
            var contentPolicy: NSFileProviderContentPolicy {
                item.isKept ? .downloadEagerlyAndKeepDownloaded : .inherited
            }
        #endif
    }

    /// The answer to a change that stays on the device, such as a tag. `changed` holds only what
    /// changed, so the rest comes from the version.
    final class LocalItem: ProviderItem {
        let lastUsedDate: Date?
        let tagData: Data?

        init?(_ changed: any NSFileProviderItem, version: NSFileProviderItemVersion) {
            let parent = changed.parentItemIdentifier
            let isOnTop = parent == .rootContainer || parent == .trashContainer
            guard
                let item = PlaceItem(
                    id: changed.itemIdentifier.rawValue, parent: isOnTop ? nil : parent.rawValue,
                    name: changed.filename, contentVersion: String(decoding: version.contentVersion, as: UTF8.self),
                    metadataVersion: String(decoding: version.metadataVersion, as: UTF8.self))
            else { return nil }
            lastUsedDate = changed.lastUsedDate ?? nil
            tagData = changed.tagData ?? nil
            super.init(item)
        }
    }

    /// The place itself, which holds the spaces.
    final class RootItem: NSObject, NSFileProviderItem {
        let filename: String

        init(name: String) { filename = name }

        var itemIdentifier: NSFileProviderItemIdentifier { .rootContainer }
        var parentItemIdentifier: NSFileProviderItemIdentifier { .rootContainer }
        var contentType: UTType { .folder }
        var capabilities: NSFileProviderItemCapabilities { [.allowsReading, .allowsContentEnumerating] }
        var itemVersion: NSFileProviderItemVersion {
            NSFileProviderItemVersion(contentVersion: Data("0".utf8), metadataVersion: Data("0".utf8))
        }
    }
#endif
