#if canImport(Security)
    import Foundation
    import Security

    /// Keeps the sign-in in a Keychain group that Hub and the extension share, on this device
    /// only. Readable after the first unlock, because the system syncs while the screen is locked.
    public struct KeychainStore: SignInStore {
        public struct Failure: Error { public let status: OSStatus }

        private let group: String
        private let place: String

        /// `group` carries the team prefix, as the entitlements of both do. `place` is the
        /// identifier of the place that the sign-in belongs to.
        public init(group: String, place: String) {
            self.group = group
            self.place = place
        }

        private var query: [CFString: Any] {
            [
                kSecClass: kSecClassGenericPassword, kSecAttrService: "dev.stube.files-provider",
                kSecAttrAccount: place, kSecAttrAccessGroup: group, kSecUseDataProtectionKeychain: true,
            ]
        }

        public func read() throws -> StoredSignIn? {
            var found: CFTypeRef?
            let status = SecItemCopyMatching(
                query.merging([kSecReturnData: true]) { $1 } as CFDictionary, &found)
            if status == errSecItemNotFound { return nil }
            guard status == errSecSuccess, let data = found as? Data else { throw Failure(status: status) }
            return try JSONDecoder().decode(StoredSignIn.self, from: data)
        }

        public func save(_ signIn: StoredSignIn?) throws {
            guard let signIn else {
                let status = SecItemDelete(query as CFDictionary)
                guard [errSecSuccess, errSecItemNotFound].contains(status) else { throw Failure(status: status) }
                return
            }
            let values: [CFString: Any] = [
                kSecValueData: try JSONEncoder().encode(signIn),
                kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
            ]
            var status = SecItemUpdate(query as CFDictionary, values as CFDictionary)
            if status == errSecItemNotFound {
                status = SecItemAdd(query.merging(values) { $1 } as CFDictionary, nil)
            }
            guard status == errSecSuccess else { throw Failure(status: status) }
        }
    }
#endif
