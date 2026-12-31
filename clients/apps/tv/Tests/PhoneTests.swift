import Foundation
import Testing
@testable import TVMedia

@MainActor private final class Fake {
    var replies: [(Int, String)] = []
    var waits: [Int] = []
    var requests: [URLRequest] = []
    var onExchange: (() async -> Void)?
    var saved: String?
    var server = "https://home.example"
    var metadata: String {
        """
        {"issuer":"\(server)","device_authorization_endpoint":"\(server)/pair",
        "token_endpoint":"\(server)/exchange","revocation_endpoint":"\(server)/end",
        "grant_types_supported":["urn:ietf:params:oauth:grant-type:device_code"]}
        """
    }

    let code = """
    {"verification_uri":"https://home.example/device","verification_uri_complete":"https://home.example/device?user_code=WDJB-MJHT",
    "device_code":"secret","user_code":"WDJB-MJHT","expires_in":600,"interval":5}
    """
    let success =
        #"{"access_token":"access","refresh_token":"new","token_type":"Bearer","expires_in":600,"scope":"music:read"}"#
    func connection(home: HomeSetting? = nil) -> Connection {
        Connection(
            server: server, read: { _ in self.saved }, save: { self.saved = $1 },
            oauth: OAuth(
                send: { request in
                    self.requests.append(request)
                    if request.url?.path == "/exchange" {
                        let hook = self.onExchange
                        self.onExchange = nil
                        await hook?()
                    }
                    if self.replies.isEmpty { throw URLError(.notConnectedToInternet) }
                    let (status, json) = self.replies.removeFirst()
                    return (
                        Data(json.utf8),
                        HTTPURLResponse(
                            url: request.url!, statusCode: status, httpVersion: nil,
                            headerFields: ["Retry-After": "12"]
                        )!
                    )
                }, wait: { self.waits.append($0) }
            ), home: home
        )
    }
}

@MainActor @Test func approveAndSignOut() async throws {
    let f = Fake()
    f.replies = [
        (200, f.metadata), (200, f.code), (400, #"{"error":"authorization_pending"}"#),
        (400, #"{"error":"slow_down"}"#), (429, ""), (200, f.success), (200, ""),
    ]
    let c = f.connection()
    await c.connect()
    #expect(f.waits == [5, 5, 10, 12])
    #expect(c.api != nil && c.scopes == ["music:read"])
    #expect(f.saved == "new")
    #expect(f.requests[1].url?.path == "/pair")
    #expect(try String(decoding: #require(f.requests[1].httpBody), as: UTF8.self).contains("photos%3Aread%20music%3Aread"))
    await c.signOut()
    #expect(f.saved == nil && c.api == nil)
    #expect(f.requests.last?.url?.path == "/end")
}

@MainActor @Test func retryAndRotate() async {
    let f = Fake()
    f.saved = "old"
    let c = f.connection()
    await c.connect()
    #expect(f.saved == "old" && c.api == nil)
    f.replies = [(200, f.metadata), (200, f.success)]
    f.onExchange = { [weak c] in await c?.connect() }
    await c.connect()
    #expect(f.onExchange == nil)
    #expect(f.saved == "new" && c.api != nil)
    #expect(f.requests.count == 3)
    f.replies = [(200, f.metadata), (400, #"{"error":"invalid_grant"}"#)]
    c.suspend()
    await c.resume()
    #expect(c.api == nil && f.saved == nil && c.server == f.server)
}

@MainActor @Test func refusedOrExpired() async {
    for error in ["access_denied", "expired_token"] {
        let f = Fake()
        f.replies = [(200, f.metadata), (200, f.code), (400, "{\"error\":\"\(error)\"}")]
        let c = f.connection()
        await c.connect()
        #expect(c.api == nil && f.saved == nil && c.code == nil && c.message != nil)
        #expect(f.requests.count == 3)
    }
}

@MainActor @Test func unsafeOrOldServer() async {
    let f = Fake()
    let c = f.connection()
    f.replies = [
        (200, f.metadata.replacingOccurrences(of: f.server + "/exchange", with: "https://other.invalid/token"))
    ]
    await c.connect()
    #expect(f.requests.count == 1)
    f.replies = [(200, f.metadata), (404, "")]
    await c.connect()
    #expect(c.message == "Update your Stube server.")
}

@MainActor @Test func rejectUnsafeApproval() async {
    let f = Fake()
    let c = f.connection()
    f.replies = [
        (200, f.metadata), (200, f.code.replacingOccurrences(of: f.server, with: "https://other.invalid")),
    ]
    await c.connect()
    #expect(f.waits.isEmpty && c.code == nil)
    f.replies = [
        (200, f.metadata), (200, f.code),
        (200, f.success.replacingOccurrences(of: "music:read", with: "music:write")),
    ]
    await c.connect()
    #expect(c.api == nil && f.saved == nil)
}

@MainActor @Test func rateLimitDoesNotBlockSignOut() async {
    let f = Fake()
    f.saved = "old"
    let c = f.connection()
    f.replies = [(429, ""), (200, f.metadata), (200, "")]
    await c.resume()
    await c.connect()
    #expect(!c.busy && f.requests.count == 1)
    await c.signOut()
    #expect(f.saved == nil && f.requests.last?.url?.path == "/end")
}

private let named =
    #"{"access_token":"access","refresh_token":"new","token_type":"Bearer","expires_in":600,"scope":"music:read openid profile"}"#
private let names = #"{"sub":"a","name":"Alice","preferred_username":"alice","household_name":"Home"}"#

extension Fake {
    fileprivate var metadataWithNames: String {
        metadata.replacingOccurrences(of: #""issuer""#, with: "\"userinfo_endpoint\":\"\(server)/who\",\"issuer\"")
    }
}

@MainActor @Test func accountNamesThePerson() async throws {
    let f = Fake()
    f.replies = [(200, f.metadataWithNames), (200, f.code), (200, named), (200, names)]
    let c = f.connection()
    await c.connect()
    #expect(c.person == Person(name: "Alice", householdName: "Home"))
    #expect(c.scopes == ["music:read"])
    let asked = try String(decoding: #require(f.requests[1].httpBody), as: UTF8.self)
    #expect(asked.contains("openid%20profile"))
    let last = try #require(f.requests.last)
    #expect(last.url?.path == "/who" && last.httpMethod == "GET")
    #expect(last.value(forHTTPHeaderField: "Authorization") == "Bearer access")
}

@MainActor @Test func olderServerSignsInWithoutNames() async throws {
    let f = Fake()
    f.replies = [
        (200, f.metadataWithNames), (400, #"{"error":"invalid_scope"}"#), (200, f.code), (200, f.success),
    ]
    let c = f.connection()
    await c.connect()
    #expect(c.api != nil && c.person == nil && c.message == nil)
    let again = try String(decoding: #require(f.requests[2].httpBody), as: UTF8.self)
    #expect(!again.contains("profile"))
    #expect(f.requests.count == 4)
}

@MainActor @Test func failedNamesLeaveTheLibrariesOpen() async {
    let f = Fake()
    f.replies = [(200, f.metadataWithNames), (200, f.code), (200, named), (503, "")]
    let c = f.connection()
    await c.connect()
    #expect(c.api != nil && c.person == nil && c.message == nil && f.saved == "new")
}

@MainActor @Test func namesComeOnlyFromTheSameServer() async {
    let f = Fake()
    f.replies = [(200, f.metadataWithNames.replacingOccurrences(of: "home.example/who", with: "evil.example/who"))]
    let c = f.connection()
    await c.connect()
    #expect(c.api == nil && f.requests.count == 1)
}

@MainActor @Test func signOutForgetsTheNames() async {
    let f = Fake()
    f.replies = [(200, f.metadataWithNames), (200, f.code), (200, named), (200, names), (200, "")]
    let c = f.connection()
    await c.connect()
    #expect(c.person != nil)
    await c.signOut()
    #expect(c.person == nil && c.api == nil)
}

@MainActor @Test func signOutClearsTheHomeScreen() async throws {
    let f = Fake()
    f.replies = [(200, f.metadata), (200, f.code), (200, f.success), (200, "")]
    let home = HomeAlbums(folder: FileManager.default.temporaryDirectory.appending(path: UUID().uuidString))
    let setting = HomeSetting(home: home, defaults: UserDefaults(suiteName: UUID().uuidString)!, changed: {})
    let c = f.connection(home: setting)
    await c.connect()
    setting.turn(on: true)
    try home.show([("stube:photos:album:01900000-0000-7000-8000-000000000001", "Summer", Data())])
    await c.signOut()
    #expect(home.albums.isEmpty && !setting.on)
}
