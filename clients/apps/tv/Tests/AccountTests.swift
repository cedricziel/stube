import Testing

@testable import TVMedia

@Test func accountNamesServerAndLibraries() {
    let both = AccountSummary(server: "https://home.example/", scopes: ["photos:read", "music:read"])
    #expect(both.server == "home.example")
    #expect(both.libraries.map(\.name) == ["Photos and videos", "Music"])
    #expect(both.libraries.map(\.available) == [true, true])

    let photos = AccountSummary(server: "https://home.example:8443", scopes: ["photos:read"])
    #expect(photos.server == "home.example:8443")
    #expect(photos.libraries.map(\.available) == [true, false])
}
