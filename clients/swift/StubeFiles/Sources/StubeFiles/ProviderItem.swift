#if canImport(FileProvider)
    import FileProvider
    import UniformTypeIdentifiers

    /// What the system stores about an item.
    final class ProviderItem: NSObject, NSFileProviderItem {
        private let item: PlaceItem

        init(_ item: PlaceItem) { self.item = item }

        var itemIdentifier: NSFileProviderItemIdentifier { NSFileProviderItemIdentifier(item.id) }
        var parentItemIdentifier: NSFileProviderItemIdentifier {
            item.parent.map { NSFileProviderItemIdentifier($0) } ?? .rootContainer
        }
        var filename: String { item.name }
        var contentType: UTType {
            if item.kind == .folder { return .folder }
            let ending = (item.name as NSString).pathExtension
            return UTType(filenameExtension: ending) ?? item.mediaType.flatMap { UTType(mimeType: $0) } ?? .data
        }
        var capabilities: NSFileProviderItemCapabilities {
            var allowed: NSFileProviderItemCapabilities = .allowsReading
            if item.kind == .folder { allowed.insert(.allowsContentEnumerating) }
            if item.canEdit {
                // On a folder it allows adding to it.
                allowed.insert(.allowsWriting)
                if !item.isSpace { allowed.formUnion([.allowsRenaming, .allowsReparenting, .allowsDeleting]) }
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
    }

    /// An item as the system has it, for changes that stay on the device, such as tags.
    final class LocalItem: NSObject, NSFileProviderItem {
        let itemIdentifier: NSFileProviderItemIdentifier
        let parentItemIdentifier: NSFileProviderItemIdentifier
        let filename: String
        let contentType: UTType
        let capabilities: NSFileProviderItemCapabilities
        let itemVersion: NSFileProviderItemVersion
        let documentSize: NSNumber?
        let creationDate: Date?
        let contentModificationDate: Date?
        let lastUsedDate: Date?
        let tagData: Data?

        /// `version` is the one the server gave, because nothing changes there.
        init(_ item: any NSFileProviderItem, version: NSFileProviderItemVersion) {
            itemIdentifier = item.itemIdentifier
            parentItemIdentifier = item.parentItemIdentifier
            filename = item.filename
            contentType = item.contentType ?? .data
            capabilities = item.capabilities ?? .allowsReading
            itemVersion = version
            documentSize = item.documentSize ?? nil
            creationDate = item.creationDate ?? nil
            contentModificationDate = item.contentModificationDate ?? nil
            lastUsedDate = item.lastUsedDate ?? nil
            tagData = item.tagData ?? nil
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
