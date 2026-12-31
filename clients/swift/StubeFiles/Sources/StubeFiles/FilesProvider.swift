#if canImport(FileProvider)
    import FileProvider

    /// Stube's place in the Files app and Finder. Each extension subclasses it and says where
    /// Hub leaves the sign-in.
    open class FilesProvider: NSObject, NSFileProviderReplicatedExtension {
        private let domain: NSFileProviderDomain
        private let place: FilesPlace
        private let shelf: AnchorShelf

        public required convenience init(domain: NSFileProviderDomain) {
            let group = Bundle.main.object(forInfoDictionaryKey: "StubeKeychainGroup") as? String ?? ""
            let keeper = PlaceKeeper(places: FileProviderPlaces()) {
                SignIn(store: KeychainStore(group: group, place: $0))
            }
            let home = NSLocalizedString("Home", bundle: .main, comment: "The member's own space")
            self.init(
                domain: domain,
                place: FilesPlace(homeName: home, client: keeper.client(of: domain.identifier.rawValue)),
                anchors: URL.applicationSupportDirectory.appending(path: "Anchors"))
        }

        public init(domain: NSFileProviderDomain, place: FilesPlace, anchors: URL) {
            self.domain = domain
            self.place = place
            shelf = AnchorShelf(directory: anchors.appending(path: domain.identifier.rawValue))
        }

        open func invalidate() {}

        open func item(
            for identifier: NSFileProviderItemIdentifier, request: NSFileProviderRequest,
            completionHandler: @escaping ((any NSFileProviderItem)?, (any Error)?) -> Void
        ) -> Progress {
            if identifier == .rootContainer {
                completionHandler(RootItem(name: domain.displayName), nil)
                return Progress()
            }
            let done = Unchecked(value: completionHandler)
            return run { [place] _ in
                do {
                    done.value(ProviderItem(try await place.item(identifier.rawValue)), nil)
                } catch {
                    done.value(nil, providerError(error))
                }
            }
        }

        open func fetchContents(
            for itemIdentifier: NSFileProviderItemIdentifier, version requestedVersion: NSFileProviderItemVersion?,
            request: NSFileProviderRequest,
            completionHandler: @escaping (URL?, (any NSFileProviderItem)?, (any Error)?) -> Void
        ) -> Progress {
            let done = Unchecked(value: completionHandler)
            return run { [place] progress in
                do {
                    let (file, item) = try await place.download(itemIdentifier.rawValue) { task in
                        progress.addChild(task.progress, withPendingUnitCount: 100)
                    }
                    done.value(file, ProviderItem(item), nil)
                } catch {
                    done.value(nil, nil, providerError(error))
                }
            }
        }

        open func enumerator(
            for containerItemIdentifier: NSFileProviderItemIdentifier, request: NSFileProviderRequest
        ) throws -> any NSFileProviderEnumerator {
            switch containerItemIdentifier {
            case .workingSet: ChangesEnumerator(place: place, shelf: shelf)
            // Also what iOS 17 gets, where the trash cannot be switched off.
            case .trashContainer: throw CocoaError(.featureUnsupported)
            default: FolderEnumerator(place: place, folder: containerItemIdentifier)
            }
        }

        open func createItem(
            basedOn itemTemplate: any NSFileProviderItem, fields: NSFileProviderItemFields, contents url: URL?,
            options: NSFileProviderCreateItemOptions, request: NSFileProviderRequest,
            completionHandler:
                @escaping ((any NSFileProviderItem)?, NSFileProviderItemFields, Bool, (any Error)?) -> Void
        ) -> Progress {
            completionHandler(nil, [], false, CocoaError(.fileWriteNoPermission))
            return Progress()
        }

        /// Refuses instead of answering with the server's item, which would undo an edit without
        /// a word.
        open func modifyItem(
            _ item: any NSFileProviderItem, baseVersion version: NSFileProviderItemVersion,
            changedFields: NSFileProviderItemFields, contents newContents: URL?,
            options: NSFileProviderModifyItemOptions, request: NSFileProviderRequest,
            completionHandler:
                @escaping ((any NSFileProviderItem)?, NSFileProviderItemFields, Bool, (any Error)?) -> Void
        ) -> Progress {
            completionHandler(nil, [], false, CocoaError(.fileWriteNoPermission))
            return Progress()
        }

        open func deleteItem(
            identifier: NSFileProviderItemIdentifier, baseVersion version: NSFileProviderItemVersion,
            options: NSFileProviderDeleteItemOptions, request: NSFileProviderRequest,
            completionHandler: @escaping ((any Error)?) -> Void
        ) -> Progress {
            completionHandler(NSFileProviderError(.deletionRejected))
            return Progress()
        }

        /// Does `work`, which ends early when the system cancels the progress.
        private func run(_ work: @escaping @Sendable (Progress) async -> Void) -> Progress {
            let progress = Progress(totalUnitCount: 100)
            let task = Task {
                await work(progress)
                progress.completedUnitCount = 100
            }
            progress.cancellationHandler = { task.cancel() }
            return progress
        }
    }
#endif
