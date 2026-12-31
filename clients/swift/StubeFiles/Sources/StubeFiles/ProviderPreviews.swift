#if canImport(FileProvider)
    import FileProvider

    extension FilesProvider: NSFileProviderThumbnailing {
        /// The system asks for a whole folder at once. A few at a time leave room for the rest.
        private static var atOnce: Int { 4 }

        public func fetchThumbnails(
            for itemIdentifiers: [NSFileProviderItemIdentifier], requestedSize size: CGSize,
            perThumbnailCompletionHandler:
                @escaping (NSFileProviderItemIdentifier, Data?, (any Error)?) -> Void,
            completionHandler: @escaping ((any Error)?) -> Void
        ) -> Progress {
            let one = Unchecked(value: perThumbnailCompletionHandler)
            let done = Unchecked(value: completionHandler)
            let pixels = Double(max(size.width, size.height))
            return run { [place] _ in
                await withTaskGroup(of: Void.self) { group in
                    for (index, identifier) in itemIdentifiers.enumerated() {
                        if index >= Self.atOnce { await group.next() }
                        group.addTask {
                            do {
                                let picture = try await place.preview(of: identifier.rawValue, pixels: pixels)
                                one.value(identifier, picture, nil)
                            } catch {
                                one.value(identifier, nil, providerError(error))
                            }
                        }
                    }
                }
                done.value(Task.isCancelled ? CocoaError(.userCancelled) : nil)
            }
        }
    }
#endif
