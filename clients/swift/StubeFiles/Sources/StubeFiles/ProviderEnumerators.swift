#if canImport(FileProvider)
    import FileProvider
    import os

    private let log = Logger(subsystem: "dev.stube.general.files", category: "changes")

    /// The system calls observers from any thread, but Apple's types do not say so.
    struct Unchecked<Value>: @unchecked Sendable { let value: Value }

    /// Lists one folder, or the spaces.
    @available(macOS 14, *)
    final class FolderEnumerator: NSObject, NSFileProviderEnumerator {
        private let place: FilesPlace
        private let folder: NSFileProviderItemIdentifier

        init(place: FilesPlace, folder: NSFileProviderItemIdentifier) {
            self.place = place
            self.folder = folder
        }

        func invalidate() {}

        /// Always lists to the end: a page token of the system holds at most 500 bytes, and the
        /// server's may be longer.
        func enumerateItems(for observer: any NSFileProviderEnumerationObserver, startingAt page: NSFileProviderPage) {
            let observer = Unchecked(value: observer)
            Task { [place, folder] in
                do {
                    if folder == .rootContainer {
                        observer.value.didEnumerate(try await place.topLevel().map(ProviderItem.init))
                    } else {
                        var cursor: String?
                        repeat {
                            let page = try await place.children(of: folder.rawValue, after: cursor)
                            observer.value.didEnumerate(page.items.map(ProviderItem.init))
                            cursor = page.next
                        } while cursor != nil
                    }
                    observer.value.finishEnumerating(upTo: nil)
                } catch {
                    observer.value.finishEnumeratingWithError(providerError(error))
                }
            }
        }
    }

    /// Lists the trash of all spaces.
    @available(macOS 14, *)
    final class TrashEnumerator: NSObject, NSFileProviderEnumerator {
        private let place: FilesPlace

        init(place: FilesPlace) { self.place = place }

        func invalidate() {}

        func enumerateItems(for observer: any NSFileProviderEnumerationObserver, startingAt page: NSFileProviderPage) {
            let observer = Unchecked(value: observer)
            Task { [place] in
                do {
                    var cursor: TrashCursor?
                    repeat {
                        let page = try await place.trashed(after: cursor)
                        observer.value.didEnumerate(page.items.map(ProviderItem.init))
                        cursor = page.next
                    } while cursor != nil
                    observer.value.finishEnumerating(upTo: nil)
                } catch {
                    observer.value.finishEnumeratingWithError(providerError(error))
                }
            }
        }
    }

    /// Tells the system what changed. Changes of all folders arrive here.
    @available(macOS 14, *)
    final class ChangesEnumerator: NSObject, NSFileProviderEnumerator {
        private let place: FilesPlace
        private let shelf: AnchorShelf

        init(place: FilesPlace, shelf: AnchorShelf) {
            self.place = place
            self.shelf = shelf
        }

        func invalidate() {}

        /// Holds nothing of its own: folders are listed when somebody opens them.
        func enumerateItems(for observer: any NSFileProviderEnumerationObserver, startingAt page: NSFileProviderPage) {
            observer.finishEnumerating(upTo: nil)
        }

        func currentSyncAnchor(completionHandler: @escaping (NSFileProviderSyncAnchor?) -> Void) {
            let done = Unchecked(value: completionHandler)
            Task { [place, shelf] in
                do {
                    done.value(NSFileProviderSyncAnchor(try await shelf.token(for: place.anchor())))
                } catch {
                    let error = error as NSError
                    log.error("No sync anchor: \(error.domain, privacy: .public) \(error.code)")
                    done.value(nil)
                }
            }
        }

        func enumerateChanges(for observer: any NSFileProviderChangeObserver, from anchor: NSFileProviderSyncAnchor) {
            let observer = Unchecked(value: observer)
            Task { [place, shelf] in
                do {
                    let known = try await shelf.anchor(for: anchor.rawValue, in: place)
                    let changes = try await place.changes(since: known)
                    observer.value.didUpdate(changes.updated.map(ProviderItem.init))
                    observer.value.didDeleteItems(
                        withIdentifiers: changes.deleted.map { NSFileProviderItemIdentifier($0) })
                    observer.value.finishEnumeratingChanges(
                        upTo: NSFileProviderSyncAnchor(try shelf.token(for: changes.anchor)), moreComing: changes.more)
                } catch {
                    observer.value.finishEnumeratingWithError(providerError(error))
                }
            }
        }
    }

    /// What the system understands. It asks again after `serverUnreachable`, and shows the way
    /// to Hub after `notAuthenticated`.
    func providerError(_ error: any Error) -> NSError {
        let code: NSFileProviderError.Code
        switch error {
        case PlaceError.gone: code = .noSuchItem
        case PlaceError.expired: code = .syncAnchorExpired
        // It keeps the draft, marked as not sent, until the file changes again.
        case PlaceError.refused: code = .cannotSynchronize
        case PlaceError.full: code = .insufficientQuota
        case PlaceError.notEmpty: code = .directoryNotEmpty
        case SignInError.ended: code = .notAuthenticated
        case is CancellationError: return CocoaError(.userCancelled) as NSError
        case let error as URLError where error.code == .cancelled: return CocoaError(.userCancelled) as NSError
        case let error as NSFileProviderError: return error as NSError
        case let error as CocoaError: return error as NSError
        default: code = .serverUnreachable
        }
        return NSFileProviderError(code) as NSError
    }
#endif
