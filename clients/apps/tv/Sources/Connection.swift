import Foundation
import Observation
import Security

#if os(tvOS)
    import TVServices
#endif

private enum Credential {
    static var query: [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: "dev.getstube.tv.refresh",
            kSecAttrAccount as String: "viewer",
        ]
    }
    static func read() throws -> String? {
        var request = query
        request[kSecReturnData as String] = true
        var item: CFTypeRef?
        let status = SecItemCopyMatching(request as CFDictionary, &item)
        if status == errSecItemNotFound { return nil }
        guard status == errSecSuccess, let data = item as? Data else { throw SignInError.storage }
        return String(decoding: data, as: UTF8.self)
    }
    static func save(_ value: String?) throws {
        guard let value else {
            let status = SecItemDelete(query as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else { throw SignInError.storage }
            return
        }
        let fields =
            [
                kSecValueData as String: Data(value.utf8),
                kSecAttrAccessible as String: kSecAttrAccessibleWhenUnlockedThisDeviceOnly,
            ] as [String: Any]
        var status = SecItemUpdate(query as CFDictionary, fields as CFDictionary)
        if status == errSecItemNotFound {
            status = SecItemAdd(query.merging(fields) { _, new in new } as CFDictionary, nil)
        }
        guard status == errSecSuccess else { throw SignInError.storage }
    }
}

@MainActor @Observable
final class Connection {
    var api: Media?
    weak var playing: Stream?
    /// The music that goes on while someone browses.
    private(set) var music: Stream?
    var server: String
    var message: String?
    var code: Challenge?
    var scopes = Set<String>()
    private(set) var person: Person?
    private(set) var busy = false
    private(set) var remembered = false
    private let read: (String) throws -> String?
    private let save: (String, String?) throws -> Void
    private let oauth: OAuth
    let home: HomeSetting?
    private var retryAfter: ContinuousClock.Instant?
    private var revoke: URL?
    private var suspended = false
    private var timer: Task<Void, Never>?
    private var operation: Task<Void, Never>?

    init(
        server: String, read: @escaping (String) throws -> String?,
        save: @escaping (String, String?) throws -> Void, oauth: OAuth,
        home: HomeSetting? = nil
    ) {
        self.server = server
        self.read = read
        self.save = save
        self.oauth = oauth
        self.home = home
        remembered = (try? read(server)) != nil
    }

    convenience init() {
        let stored = try? Credential.read()
        let address =
            stored?.components(separatedBy: "\n").first ?? UserDefaults.standard.string(forKey: "server") ?? ""
        self.init(
            server: address,
            read: { origin in
                guard let stored = try Credential.read() else { return nil }
                let parts = stored.split(separator: "\n", maxSplits: 1)
                guard parts.count == 2, parts[0] == origin else { throw SignInError.storage }
                return String(parts[1])
            },
            save: { origin, token in
                UserDefaults.standard.set(origin, forKey: "server")
                try Credential.save(token.map { origin + "\n" + $0 })
            }, oauth: OAuth(),
            home: HomeAlbums.shared.map { home in
                HomeSetting(home: home, defaults: .standard) {
                    #if os(tvOS)
                        TVTopShelfContentProvider.topShelfContentDidChange()
                    #endif
                }
            })
    }

    func play(_ queue: TrackQueue) {
        guard let api else { return }
        music?.stop()
        let next = Stream(api: api, queue: queue, connection: self)
        music = next
        next.play()
    }

    private func clearMedia() {
        timer?.cancel()
        timer = nil
        playing?.stop()
        music?.stop()
        music = nil
        api?.close()
        api = nil
        code = nil
    }

    func suspend() {
        suspended = true
        if !remembered { operation?.cancel() }
        clearMedia()
    }

    func resume() async {
        suspended = false
        if let operation { await operation.value }
        if remembered && api == nil && !busy { await connect() }
    }

    func cancel() {
        operation?.cancel()
        code = nil
    }

    func connect() async {
        guard !busy, !suspended else { return }
        if let retryAfter, ContinuousClock.now < retryAfter {
            message = "Too many requests. Please wait before trying again."
            return
        }
        busy = true
        message = nil
        let task = Task { await authorize() }
        operation = task
        await task.value
    }

    private func authorize() async {
        defer {
            busy = false
            operation = nil
            code = nil
        }
        do {
            let info = try await oauth.discover(server)
            try Task.checkCancellation()
            revoke = info.revocationEndpoint
            let grant = try await oauth.authorize(info, refresh: try read(server)) { code = $0 }
            try Task.checkCancellation()
            let allowed = Set(grant.scope.split(separator: " ").map(String.init))
            let libraries = allowed.intersection(["photos:read", "music:read"])
            guard !libraries.isEmpty, allowed.subtracting(libraries).isSubset(of: ["openid", "profile"]),
                grant.tokenType.lowercased() == "bearer", !grant.refreshToken.isEmpty,
                !grant.accessToken.isEmpty, grant.expiresIn > 0
            else { throw SignInError.scopes }
            try save(server, grant.refreshToken)
            remembered = true
            guard !suspended else { return }
            scopes = libraries
            if let api {
                try api.replace(server: server, token: grant.accessToken)
            } else {
                api = try Media(server: server, token: grant.accessToken)
                refreshHome()
            }
            timer = Task { [weak self] in
                do { try await Task.sleep(for: .seconds(max(1, min(86400, grant.expiresIn) - 30))) } catch {
                    return
                }
                await self?.connect()
            }
            if allowed.contains("profile"), let url = info.userinfoEndpoint,
                let known = await oauth.person(grant.accessToken, at: url), remembered
            {
                person = known
            }
        } catch {
            clearMedia()
            guard !Task.isCancelled else { return }
            if error as? SignInError == .revoked { forget() }
            if let limit = error as? OAuth.Limited {
                message = "Too many requests. Try again in \(limit.seconds) seconds."
                retryAfter = .now.advanced(by: .seconds(min(limit.seconds, 86400)))
            } else {
                message = (error as? SignInError ?? .unavailable).rawValue
            }
        }
    }

    /// Saves the current albums for the home screen, when it shows them.
    func refreshHome() {
        guard let home, let api, scopes.contains("photos:read") else { return }
        Task {
            do {
                try await home.refresh {
                    try await api.page(.albums).items
                } picture: {
                    try await api.read(.preview($0)).0
                }
            } catch MediaError.denied {
                denied(api)
            } catch {}
        }
    }

    private func forget() {
        clearMedia()
        person = nil
        home?.turn(on: false)
        do {
            if remembered { try save(server, nil) }
            remembered = false
        } catch { message = SignInError.storage.rawValue }
    }

    func signOut() async {
        guard !busy else { return }
        busy = true
        defer { busy = false }
        message = nil
        let token = try? read(server)
        forget()
        guard let token else { return }
        do {
            if revoke == nil { revoke = try await oauth.discover(server).revocationEndpoint }
            guard let revoke else { throw SignInError.unavailable }
            try await oauth.revoke(token, at: revoke)
        } catch { message = "Signed out here. End the TV session in Stube Settings." }
    }

    func denied(_ source: Media) {
        guard api === source else { return }
        cancel()
        message = SignInError.revoked.rawValue
        forget()
    }
}
