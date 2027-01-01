#if canImport(FileProvider)
    import FileProvider

    @available(macOS 14, *)
    extension FilesProvider: NSFileProviderThumbnailing {
        public func fetchThumbnails(
            for itemIdentifiers: [NSFileProviderItemIdentifier], requestedSize size: CGSize,
            perThumbnailCompletionHandler:
                @escaping (NSFileProviderItemIdentifier, Data?, (any Error)?) -> Void,
            completionHandler: @escaping ((any Error)?) -> Void
        ) -> Progress {
            let one = Unchecked(value: perThumbnailCompletionHandler)
            let done = Unchecked(value: completionHandler)
            let ids = itemIdentifiers.map(\.rawValue)
            let pixels = Double(max(size.width, size.height))
            return run { [place] _ in
                await place.previews(of: ids, pixels: pixels) { id, preview in
                    let identifier = NSFileProviderItemIdentifier(id)
                    switch preview {
                    case .success(let picture): one.value(identifier, picture, nil)
                    case .failure(let error): one.value(identifier, nil, providerError(error))
                    }
                }
                done.value(Task.isCancelled ? CocoaError(.userCancelled) : nil)
            }
        }
    }
#endif
