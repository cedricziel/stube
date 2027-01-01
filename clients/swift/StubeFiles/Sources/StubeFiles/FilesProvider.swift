#if canImport(FileProvider)
    import FileProvider

    /// Stube's place in the Files app and Finder. Each extension subclasses it and says where
    /// Hub leaves the sign-in.
    @available(macOS 14, *)
    open class FilesProvider: NSObject, NSFileProviderReplicatedExtension {
        let domain: NSFileProviderDomain
        let place: FilesPlace
        private let shelf: AnchorShelf
        /// The address of Stube, for links to it.
        let server: @Sendable () async -> String?

        public required convenience init(domain: NSFileProviderDomain) {
            let group = Bundle.main.object(forInfoDictionaryKey: "StubeKeychainGroup") as? String ?? ""
            let signIn: @Sendable (String) -> SignIn = { SignIn(store: KeychainStore(group: group, place: $0)) }
            let keeper = PlaceKeeper(places: FileProviderPlaces(), signIn: signIn)
            let identifier = domain.identifier.rawValue
            let home = NSLocalizedString("Home", bundle: .main, comment: "The member's own space")
            let label = NSLocalizedString("edited on %@", bundle: .main, comment: "After a file's name: a device")
            self.init(
                domain: domain,
                place: FilesPlace(
                    homeName: home, draftLabel: String(format: label, Self.device),
                    kept: KeptItems(
                        file: placeFolder(identifier, in: URL.applicationSupportDirectory.appending(path: "Kept"))),
                    client: keeper.client(of: identifier)),
                anchors: URL.applicationSupportDirectory.appending(path: "Anchors"),
                server: { try? await signIn(identifier).server() })
        }

        /// Public, or a subclass in another module would not inherit `init(domain:)`.
        public init(
            domain: NSFileProviderDomain, place: FilesPlace, anchors: URL,
            server: @escaping @Sendable () async -> String?
        ) {
            self.domain = domain
            self.server = server
            self.place = place
            shelf = AnchorShelf(directory: placeFolder(domain.identifier.rawValue, in: anchors))
            super.init()
            // What the server refused, or had no room for, may pass by now. The system does not ask
            // again by itself.
            for code in [NSFileProviderError.Code.cannotSynchronize, .insufficientQuota] {
                NSFileProviderManager(for: domain)?.signalErrorResolved(NSFileProviderError(code)) { _ in }
            }
        }

        /// The Mac's name. iOS keeps the device's own name from apps.
        private static var device: String {
            #if os(macOS)
                return Host.current().localizedName ?? "Mac"
            #else
                var system = utsname()
                uname(&system)
                let model = withUnsafeBytes(of: &system.machine) { String(decoding: $0.prefix(4), as: UTF8.self) }
                return model == "iPad" ? "iPad" : "iPhone"
            #endif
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
                    done.value(ProviderItem(try await place.itemOrTrashed(identifier.rawValue)), nil)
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
            case .trashContainer: TrashEnumerator(place: place)
            default: FolderEnumerator(place: place, folder: containerItemIdentifier)
            }
        }

        open func createItem(
            basedOn itemTemplate: any NSFileProviderItem, fields: NSFileProviderItemFields, contents url: URL?,
            options: NSFileProviderCreateItemOptions, request: NSFileProviderRequest,
            completionHandler:
                @escaping ((any NSFileProviderItem)?, NSFileProviderItemFields, Bool, (any Error)?) -> Void
        ) -> Progress {
            let done = Unchecked(value: completionHandler)
            let (draft, name) = (itemTemplate.itemIdentifier.rawValue, itemTemplate.filename)
            let folder = itemTemplate.parentItemIdentifier.rawValue
            let isFolder = itemTemplate.contentType?.conforms(to: .directory) ?? false
            // The system lists again what it had before, and has no bytes of what was not downloaded.
            let isKnown = options.contains(.mayAlreadyExist)
            return run { [place] progress in
                do {
                    let item: PlaceItem
                    if FilesPlace.staysLocal(name) {
                        throw NSFileProviderError(.excludedFromSync)
                    } else if isFolder {
                        item = try await place.addFolder(named: name, to: folder, draft: draft, adopting: isKnown)
                    } else if let url {
                        item = try await place.add(
                            url, named: name, to: folder, draft: draft, sent: Self.report(url, to: progress))
                    } else if isKnown {
                        return done.value(nil, [], false, nil)
                    } else {
                        // Such as a symbolic link, which Stube has no place for.
                        throw CocoaError(.featureUnsupported)
                    }
                    done.value(ProviderItem(item), [], false, nil)
                } catch {
                    done.value(nil, [], false, providerError(error))
                }
            }
        }

        open func modifyItem(
            _ item: any NSFileProviderItem, baseVersion version: NSFileProviderItemVersion,
            changedFields: NSFileProviderItemFields, contents newContents: URL?,
            options: NSFileProviderModifyItemOptions, request: NSFileProviderRequest,
            completionHandler:
                @escaping ((any NSFileProviderItem)?, NSFileProviderItemFields, Bool, (any Error)?) -> Void
        ) -> Progress {
            // Opening a file changes when it was last used. Such a change must not wait for the
            // server: a waiting change counts as a draft, which keeps the place after its sign-in ended.
            if changedFields.isDisjoint(with: [.contents, .filename, .parentItemIdentifier]),
                let known = LocalItem(item, version: version)
            {
                completionHandler(known, [], false, nil)
                return Progress()
            }
            let done = Unchecked(value: completionHandler)
            let (id, name) = (item.itemIdentifier.rawValue, item.filename)
            let folder = item.parentItemIdentifier.rawValue
            let newName = changedFields.contains(.filename) ? name : nil
            let toTrash = changedFields.contains(.parentItemIdentifier) && item.parentItemIdentifier == .trashContainer
            let newFolder = changedFields.contains(.parentItemIdentifier) && !toTrash ? folder : nil
            let contents = changedFields.contains(.contents) ? newContents : nil
            let base = Int64(String(decoding: version.contentVersion, as: UTF8.self))
            let row = PlaceItem.version(from: String(decoding: version.metadataVersion, as: UTF8.self))
            return run { [place, domain = Unchecked(value: domain)] progress in
                do {
                    var current: PlaceItem?
                    if let contents {
                        do {
                            // An unknown version counts as an old one: then the draft is kept beside.
                            let saved = try await place.replace(
                                id, with: contents, base: base ?? 0, named: name, in: folder,
                                sent: Self.report(contents, to: progress))
                            if saved.isStale {
                                Self.showChanges(in: domain.value)
                                return done.value(ProviderItem(saved.item), [], true, nil)
                            }
                            current = saved.item
                        } catch PlaceError.gone {
                            Self.showChanges(in: domain.value)
                            throw PlaceError.gone
                        }
                    }
                    if toTrash {
                        do {
                            try await place.trash(id, withContents: true)
                        } catch PlaceError.refused {
                            // Back where the server has it.
                            return done.value(ProviderItem(try await place.item(id)), [], false, nil)
                        }
                        current = try await place.itemOrTrashed(id)
                    } else if newName != nil || newFolder != nil {
                        current = try await place.change(
                            id, base: current?.version ?? row ?? 0, name: newName, folder: newFolder)
                    }
                    let answer = if let current { current } else { try await place.itemOrTrashed(id) }
                    done.value(ProviderItem(answer), [], false, nil)
                } catch {
                    done.value(nil, [], false, providerError(error))
                }
            }
        }

        open func deleteItem(
            identifier: NSFileProviderItemIdentifier, baseVersion version: NSFileProviderItemVersion,
            options: NSFileProviderDeleteItemOptions, request: NSFileProviderRequest,
            completionHandler: @escaping ((any Error)?) -> Void
        ) -> Progress {
            let done = Unchecked(value: completionHandler)
            let withContents = options.contains(.recursive)
            let known = String(decoding: version.metadataVersion, as: UTF8.self)
            return run { [place] _ in
                do {
                    try await place.delete(identifier.rawValue, known: known, withContents: withContents)
                    done.value(nil)
                } catch PlaceError.refused {
                    // The system shows the item again.
                    done.value(NSFileProviderError(.deletionRejected))
                } catch {
                    done.value(providerError(error))
                }
            }
        }

        /// Moves `progress` along with the bytes of `file` that arrived.
        private static func report(_ file: URL, to progress: Progress) -> @Sendable (Int64) -> Void {
            let size = (try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
            return { sent in progress.completedUnitCount = size > 0 ? sent * 99 / Int64(size) : 0 }
        }

        /// Asks the system to look for a change that was made here, such as a draft that was saved
        /// beside its file.
        static func showChanges(in domain: NSFileProviderDomain) {
            NSFileProviderManager(for: domain)?.signalEnumerator(for: .workingSet) { _ in }
        }

        /// Does `work`, which ends early when the system cancels the progress.
        func run(_ work: @escaping @Sendable (Progress) async -> Void) -> Progress {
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
