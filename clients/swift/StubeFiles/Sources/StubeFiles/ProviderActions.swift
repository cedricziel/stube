#if os(macOS)
    import AppKit
    import FileProvider

    /// What Stube adds to Finder's context menu. The extension's `Info.plist` names the actions and
    /// says for which items Finder offers them.
    @available(macOS 14, *)
    extension FilesProvider: NSFileProviderCustomAction {
        private enum Action: String {
            case openInHub = "dev.stube.general.files.open-in-hub"
            case keep = "dev.stube.general.files.keep-downloaded"
            case release = "dev.stube.general.files.stop-keeping-downloaded"
        }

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
            switch (Action(rawValue: identifier.rawValue), items.first) {
            case (.openInHub, let item?) where items.count == 1: return openInHub(item, completionHandler)
            case (.keep, _): return keep(items, true, completionHandler)
            case (.release, _): return keep(items, false, completionHandler)
            default:
                completionHandler(CocoaError(.featureUnsupported))
                return Progress()
            }
        }

        private func keep(
            _ items: [NSFileProviderItemIdentifier], _ keep: Bool, _ completionHandler: @escaping ((any Error)?) -> Void
        ) -> Progress {
            let done = Unchecked(value: completionHandler)
            return run { [place, domain = Unchecked(value: domain)] _ in
                do {
                    try await place.keep(items.map(\.rawValue), keep)
                    Self.showChanges(in: domain.value)
                    done.value(nil)
                } catch {
                    done.value(error)
                }
            }
        }

        private func openInHub(
            _ item: NSFileProviderItemIdentifier, _ completionHandler: @escaping ((any Error)?) -> Void
        ) -> Progress {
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
