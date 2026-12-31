import Foundation
import StubeAPI
import Testing

@testable import StubeFiles

#if canImport(FoundationNetworking)
    import FoundationNetworking
#endif

private func signIn(_ store: Memory, _ tokens: Tokens, now: @escaping @Sendable () -> Date = { Date() }) -> SignIn {
    SignIn(store: store, now: now) { try await tokens.send($0) }
}

private func token(_ signIn: SignIn, fresh: Bool = false) async throws -> String? {
    try await signIn.client(fresh: fresh).listSpacesRequest().value(forHTTPHeaderField: "Authorization")
}

@Test func redeemsOnce() async throws {
    let (store, tokens) = (Memory(), Tokens(["code"]))
    let signIn = signIn(store, tokens)
    try await signIn.redeem("code", server: "https://home.example")
    #expect(store.token == "r1")
    #expect(
        tokens.asked[0].removingPercentEncoding
            == "grant_type=urn:ietf:params:oauth:grant-type:device_code&client_id=stube-files-provider&device_code=code"
    )
    await #expect(throws: SignInError.codeRefused) { try await signIn.redeem("code", server: "https://home.example") }
    #expect(store.token == "r1")
}

@Test func aCodeIsOnlySentOverHTTPS() async throws {
    let (store, tokens) = (Memory(), Tokens(["code"]))
    await #expect(throws: StubeClientError.origin) {
        try await signIn(store, tokens).redeem("code", server: "http://home.example")
    }
    #expect(tokens.asked.isEmpty)
}

@Test func oneRenewalAtATime() async throws {
    let (store, tokens) = (Memory("r0"), Tokens(["r0"]))
    let signIn = signIn(store, tokens)
    async let first = token(signIn)
    async let second = token(signIn)
    #expect(try await [first, second] == ["Bearer a1", "Bearer a1"])
    #expect(try await token(signIn) == "Bearer a1")
    #expect(tokens.asked.count == 1)
}

@Test func anOldAccessTokenIsRenewed() async throws {
    let clock = Memory()
    let tokens = Tokens(["r0"])
    let signIn = signIn(Memory("r0"), tokens, now: { Date(timeIntervalSince1970: clock.token == nil ? 0 : 880) })
    #expect(try await token(signIn) == "Bearer a1")
    try clock.save(StoredSignIn(server: "", refreshToken: "later"))
    #expect(try await token(signIn) == "Bearer a2")
    #expect(try await token(signIn, fresh: true) == "Bearer a3")
}

@Test func storesBeforeUse() async throws {
    let (store, tokens) = (Memory("r0"), Tokens(["r0"]))
    let signIn = signIn(store, tokens)
    store.fail(true)
    await #expect(throws: CocoaError.self) { try await token(signIn) }
    store.fail(false)
    // The new token is not lost: using the old one again would end the sign-in.
    #expect(try await token(signIn) == "Bearer a2")
    #expect(store.token == "r2")
}

@Test func endedSignInStopsAsking() async throws {
    let (store, tokens) = (Memory("r0"), Tokens([]))
    let signIn = signIn(store, tokens)
    await #expect(throws: SignInError.ended) { try await token(signIn) }
    await #expect(throws: SignInError.ended) { try await token(signIn) }
    #expect(tokens.asked.count == 1)
    #expect(store.token == nil)
}

@Test func noConnectionEndsNothing() async throws {
    let (store, tokens) = (Memory("r0"), Tokens(["r0"]))
    let signIn = signIn(store, tokens)
    tokens.goOffline(true)
    await #expect(throws: URLError.self) { try await token(signIn) }
    tokens.goOffline(false)
    #expect(try await token(signIn) == "Bearer a1")
}

/// Hub stores a new sign-in while the extension runs.
@Test func aNewSignInIsPickedUp() async throws {
    let (store, tokens) = (Memory("r0"), Tokens([]))
    let signIn = signIn(store, tokens)
    await #expect(throws: SignInError.ended) { try await token(signIn) }
    try store.save(StoredSignIn(server: "https://home.example", refreshToken: "new"))
    tokens.allow("new")
    #expect(try await token(signIn) == "Bearer a1")
}

@Test func aRefusedTokenIsRenewedOnce() async throws {
    let server = FakeServer(spaces: [FakeServer.Space(id: "home")])
    server.accept(["new"])
    let place = FilesPlace(homeName: "Home") { fresh in try server.client(token: fresh ? "new" : "old") }
    #expect(try await place.topLevel().count == 1)
    server.accept([])
    await #expect(throws: SignInError.ended) { try await place.topLevel() }
}

@Test func aSignInThatEndsDuringItsRenewalStaysEnded() async throws {
    let (store, tokens) = (Memory("r0"), Tokens(["r0"]))
    let signIn = SignIn(store: store) { request in
        try store.save(nil)
        return try await tokens.send(request)
    }
    await #expect(throws: SignInError.ended) { _ = try await signIn.client() }
    #expect(store.token == nil)
}
