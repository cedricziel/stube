import Foundation

struct Challenge: Decodable {
    let deviceCode, userCode: String
    let verificationUri, verificationUriComplete: URL
    let expiresIn, interval: Int
}

struct Grant: Decodable {
    let accessToken, refreshToken, scope, tokenType: String
    let expiresIn: Int
}

/// Whose sign-in the TV has.
struct Person: Decodable, Equatable {
    let name: String?
    let householdName: String?
}

enum SignInError: String, Error {
    case update = "Update your Stube server."
    case invalid = "Check your HTTPS server address."
    case expired = "Code expired. Request a new code."
    case refused = "Sign-in declined on the phone."
    case revoked = "Signed out on another device."
    case storage = "Couldn’t access the TV Keychain."
    case unavailable = "Couldn’t reach Stube. Check your connection and try again."
    case scopes = "Photos and Music are unavailable on this server."
}

@MainActor
struct OAuth {
    struct Discovery: Decodable {
        let issuer: URL
        let deviceAuthorizationEndpoint, tokenEndpoint, revocationEndpoint, userinfoEndpoint: URL?
        let grantTypesSupported: [String]?
    }
    private let grant = "urn:ietf:params:oauth:grant-type:device_code"
    var send: (URLRequest) async throws -> (Data, HTTPURLResponse) = { request in
        let (data, response) = try await session.data(for: request)
        guard let http = response as? HTTPURLResponse else { throw SignInError.unavailable }
        return (data, http)
    }
    var wait: (Int) async throws -> Void = { try await Task.sleep(for: .seconds($0)) }
    private static let session = privateSession(.ephemeral)

    private func check(_ url: URL, origin: URL) throws {
        guard url.scheme == "https", url.host() == origin.host(), url.port == origin.port,
            url.user == nil, url.password == nil, url.fragment == nil
        else { throw SignInError.invalid }
    }

    private func request(_ url: URL, _ fields: [String: String] = [:]) async throws -> Data {
        var request = URLRequest(url: url)
        if !fields.isEmpty {
            request.httpMethod = "POST"
            request.setValue("application/x-www-form-urlencoded", forHTTPHeaderField: "Content-Type")
            let form = fields.map { key, value in
                key + "=" + (value.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? "")
            }
            request.httpBody = Data((["client_id=stube-tv"] + form).joined(separator: "&").utf8)
        }
        let (data, response) = try await send(request)
        switch response.statusCode {
        case 200: return data
        case 404: throw SignInError.update
        case 429:
            throw Limited(seconds: max(1, Int(response.value(forHTTPHeaderField: "Retry-After") ?? "") ?? 60))
        case 400: throw try JSONDecoder().decode(Refusal.self, from: data)
        default: throw SignInError.unavailable
        }
    }

    struct Limited: Error { let seconds: Int }
    private struct Refusal: Decodable, Error { let error: String }

    func discover(_ server: String) async throws -> Discovery {
        guard let origin = URL(string: server, encodingInvalidCharacters: false), origin.host()?.isEmpty == false,
            origin.query == nil, ["", "/"].contains(origin.path)
        else { throw SignInError.invalid }
        try check(origin, origin: origin)
        let data = try await request(origin.appending(path: ".well-known/openid-configuration"))
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        let metadata = try decoder.decode(Discovery.self, from: data)
        guard metadata.grantTypesSupported?.contains(grant) == true,
            let start = metadata.deviceAuthorizationEndpoint, let token = metadata.tokenEndpoint
        else { throw SignInError.update }
        guard metadata.issuer.query == nil, ["", "/"].contains(metadata.issuer.path) else {
            throw SignInError.invalid
        }
        let others = [metadata.revocationEndpoint, metadata.userinfoEndpoint].compactMap { $0 }
        for url in [metadata.issuer, start, token] + others {
            try check(url, origin: origin)
        }
        return metadata
    }

    func authorize(_ info: Discovery, refresh: String?, display: (Challenge) -> Void) async throws -> Grant {
        guard let start = info.deviceAuthorizationEndpoint, let endpoint = info.tokenEndpoint else {
            throw SignInError.update
        }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        do {
            if let refresh {
                let data = try await request(endpoint, ["grant_type": "refresh_token", "refresh_token": refresh])
                return try decoder.decode(Grant.self, from: data)
            }
            let libraries = "photos:read music:read"
            let data: Data
            do {
                data = try await request(start, ["scope": libraries + " openid profile"])
            } catch let refusal as Refusal where refusal.error == "invalid_scope" {
                // An older server gives a TV no names.
                data = try await request(start, ["scope": libraries])
            }
            let code = try decoder.decode(Challenge.self, from: data)
            try check(code.verificationUri, origin: info.issuer)
            try check(code.verificationUriComplete, origin: info.issuer)
            try Task.checkCancellation()
            display(code)
            let expiry = ContinuousClock.now.advanced(by: .seconds(min(600, max(0, code.expiresIn))))
            var interval = min(600, max(1, code.interval))
            var delay = interval
            while ContinuousClock.now < expiry {
                let remaining = ContinuousClock.now.duration(to: expiry)
                if remaining <= .seconds(delay) {
                    try await Task.sleep(for: remaining)
                    break
                }
                try await wait(delay)
                try Task.checkCancellation()
                guard ContinuousClock.now < expiry else { break }
                do {
                    let answer = try await request(
                        endpoint, ["grant_type": grant, "device_code": code.deviceCode])
                    return try decoder.decode(Grant.self, from: answer)
                } catch let limit as Limited {
                    if limit.seconds > 600 { throw limit }
                    delay = max(interval, limit.seconds)
                } catch let refusal as Refusal {
                    switch refusal.error {
                    case "slow_down": interval += 5
                    case "authorization_pending": break
                    default: throw refusal
                    }
                    delay = interval
                }
            }
            throw SignInError.expired
        } catch let refusal as Refusal {
            switch refusal.error {
            case "access_denied": throw SignInError.refused
            case "invalid_grant": throw refresh == nil ? SignInError.expired : SignInError.revoked
            case "expired_token": throw SignInError.expired
            case "invalid_scope": throw SignInError.scopes
            default: throw SignInError.unavailable
            }
        }
    }

    /// The names behind `token`, or nil when the server does not answer.
    func person(_ token: String, at url: URL) async -> Person? {
        var request = URLRequest(url: url, timeoutInterval: 10)
        request.setValue("Bearer " + token, forHTTPHeaderField: "Authorization")
        guard let (data, response) = try? await send(request), response.statusCode == 200 else { return nil }
        let decoder = JSONDecoder()
        decoder.keyDecodingStrategy = .convertFromSnakeCase
        return try? decoder.decode(Person.self, from: data)
    }

    func revoke(_ token: String, at url: URL) async throws {
        _ = try await request(url, ["token": token])
    }
}
