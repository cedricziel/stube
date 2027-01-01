#if canImport(FileProvider)
    import FileProvider

    /// The places in the Files app or Finder, for the app and its extension.
    public struct FileProviderPlaces: SystemPlaces {
        public init() {}

        public func identifiers() async throws -> [String] {
            try await NSFileProviderManager.domains().map(\.identifier.rawValue)
        }

        public func add(_ identifier: String, name: String) async throws {
            let domain = Self.domain(identifier, name: name)
            try await NSFileProviderManager.add(domain)
            guard let manager = NSFileProviderManager(for: domain) else { return }
            try? await manager.signalErrorResolved(NSFileProviderError(.notAuthenticated))
            try? await manager.signalEnumerator(for: .workingSet)
        }

        public func checkForChanges(_ identifier: String) async throws {
            // The system ignores a signal for any other folder.
            try await NSFileProviderManager(for: Self.domain(identifier))?.signalEnumerator(for: .workingSet)
        }

        public func remove(_ identifier: String) async throws {
            try await NSFileProviderManager.remove(Self.domain(identifier))
        }

        public func removeKeepingDrafts(_ identifier: String) async throws -> Removal {
            #if os(macOS)
                .removed(
                    drafts: try await NSFileProviderManager.remove(
                        Self.domain(identifier), mode: .preserveDirtyUserData))
            #else
                .impossible
            #endif
        }

        public func hasDrafts(_ identifier: String) async throws -> Bool {
            guard let manager = NSFileProviderManager(for: Self.domain(identifier)) else { return false }
            let waiting = manager.enumeratorForPendingItems()
            defer { waiting.invalidate() }
            return try await withCheckedThrowingContinuation { continuation in
                let first = NSFileProviderPage(NSFileProviderPage.initialPageSortedByName as Data)
                waiting.enumerateItems(for: AnyItem(continuation), startingAt: first)
            }
        }

        public func isAllowed(_ identifier: String) async throws -> Bool {
            #if os(macOS)
                // Only what the system hands out knows this.
                try await NSFileProviderManager.domains()
                    .first { $0.identifier.rawValue == identifier }?.userEnabled ?? true
            #else
                // The Files app asks for itself when the place is opened.
                true
            #endif
        }

        private static func domain(_ identifier: String, name: String = "") -> NSFileProviderDomain {
            NSFileProviderDomain(identifier: NSFileProviderDomainIdentifier(identifier), displayName: name)
        }
    }

    /// Answers once whether the first page holds anything.
    private final class AnyItem: NSObject, NSFileProviderEnumerationObserver, @unchecked Sendable {
        private let lock = NSLock()
        private var continuation: CheckedContinuation<Bool, any Error>?
        private var found = false

        init(_ continuation: CheckedContinuation<Bool, any Error>) { self.continuation = continuation }

        func didEnumerate(_ updatedItems: [any NSFileProviderItem]) {
            lock.withLock { found = found || !updatedItems.isEmpty }
        }

        func finishEnumerating(upTo nextPage: NSFileProviderPage?) {
            answer { .success($0 || nextPage != nil) }
        }

        func finishEnumeratingWithError(_ error: any Error) { answer { _ in .failure(error) } }

        private func answer(_ result: (Bool) -> Result<Bool, any Error>) {
            let (waiting, result) = lock.withLock {
                defer { continuation = nil }
                return (continuation, result(found))
            }
            waiting?.resume(with: result)
        }
    }
#endif
