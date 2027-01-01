#if os(macOS)
    import AppKit
    import FileProvider

    /// What Stube adds to Finder's context menu. The extension's `Info.plist` names the actions and
    /// says for which items Finder offers them.
    @available(macOS 14, *)
    extension FilesProvider: NSFileProviderCustomAction {
        private static let openInHub = "dev.stube.general.files.open-in-hub"

        /// Hub, which contains the extension at `Contents/PlugIns`. Naming it keeps another app
        /// that claims the same kind of link from getting this one.
        private static var hub: URL {
            Bundle.main.bundleURL.deletingLastPathComponent().deletingLastPathComponent().deletingLastPathComponent()
        }

        public func performAction(
            identifier: NSFileProviderExtensionActionIdentifier,
            onItemsWithIdentifiers items: [NSFileProviderItemIdentifier],
            completionHandler: @escaping ((any Error)?) -> Void
        ) -> Progress {
            guard identifier.rawValue == Self.openInHub, items.count == 1, let item = items.first else {
                completionHandler(CocoaError(.featureUnsupported))
                return Progress()
            }
            let done = Unchecked(value: completionHandler)
            return run { [server] _ in
                guard let server = await server() else { return done.value(NSFileProviderError(.notAuthenticated)) }
                guard let link = HubLink.url(to: item.rawValue, on: server) else {
                    return done.value(NSFileProviderError(.noSuchItem))
                }
                NSWorkspace.shared.open([link], withApplicationAt: Self.hub, configuration: .init()) { _, error in
                    done.value(error)
                }
            }
        }
    }
#endif
