import AVFoundation
import Foundation
import Testing

@testable import TVMedia

private let uuid = "01903111-1111-7111-8111-111111111111"

@Test func authenticatedRequests() throws {
    let api = try Media(server: "https://home.example", token: "stube_pat_test")
    defer { api.close() }
    let request = try api.request(.thumb("stube:photos:asset:\(uuid)"))
    #expect(request.url?.absoluteString == "https://home.example/api/photos/v1/assets/\(uuid)/thumbnail/thumb")
    #expect(request.value(forHTTPHeaderField: "Authorization") == "Bearer stube_pat_test")
    #expect(
        try api.request(.video("stube:photos:asset:\(uuid)")).url?.path == "/api/photos/v1/assets/\(uuid)/original"
    )
    #expect(
        try api.request(.track("stube:music:track:\(uuid)")).url?.path
            == "/api/music/v1/tracks/stube:music:track:\(uuid)/stream")
    let artwork = try api.request(.artwork("stube:music:artwork:\(uuid)"))
    #expect(
        artwork.url?.absoluteString == "https://home.example/api/music/v1/artwork/stube:music:artwork:\(uuid)?size=600"
    )
    #expect(artwork.value(forHTTPHeaderField: "Authorization") == "Bearer stube_pat_test")
    #expect(throws: MediaError.invalid) { try api.request(.preview("../original")) }
    for id in [uuid, "stube:photos:asset:\(uuid)", "stube:music:artwork:not-a-uuid"] {
        #expect(throws: MediaError.invalid) { try api.request(.artwork(id)) }
    }
    for server in ["http://home.example", "https://user@home.example", "https://home.example/?token=x"] {
        #expect(throws: MediaError.invalid) { try Media(server: server, token: "stube_pat_test") }
    }
}

@Test func deniedReads() {
    for status in [401, 403] {
        #expect(throws: MediaError.denied) { try Media.validate(status, ranged: false) }
        #expect(throws: MediaError.denied) { try Media.validate(status, ranged: true) }
    }
    #expect(throws: MediaError.unavailable) { try Media.validate(302, ranged: false) }
}

@Test func ranges() throws {
    #expect(try Media.total("bytes 5-9/30", offset: 5, count: 5) == 30)
    for header in ["bytes 0-4/30", "bytes 5-10/30", "bytes 5-9/9"] {
        #expect(throws: MediaError.unavailable) { try Media.total(header, offset: 5, count: 5) }
    }
    #expect(throws: MediaError.unavailable) { try Media.validate(200, ranged: true) }
}

private let pages = [
    "https://home.invalid/api/photos/v1/albums?filter=all": #"""
    {"items":[{"id":"stube:photos:album:\#(uuid)","title":"Trips","description":"","count":1,"role":"owner",
    "shared":false,"updated_at":"2026-01-01T00:00:00Z","cover":"b"}],"next_cursor":"a&b"}
    """#,
    "https://home.invalid/api/photos/v1/albums/\(uuid)/assets?cursor=a%26b": #"""
    {"items":[{"id":"c","kind":"video","taken_local":"2026-01-01T00:00:00","favourite":false,"archived":false,
    "thumb_v":"1","has_motion":false}]}
    """#,
    "https://home.invalid/api/music/v1/tracks?sort=title": #"""
    {"items":[{"id":"d","title":"  Track  ","file":"f","file_name":"t.mp3","mime":"audio/mpeg","size":1,
    "artists":[{"id":"e","name":"  Artist  "}],
    "album":{"id":"a","title":"  Album  ","artwork":"stube:music:artwork:\#(uuid)"}}]}
    """#,
    "https://home.invalid/api/music/v1/tracks?cursor=blank&sort=title": #"""
    {"items":[
    {"id":"blank","title":"   ","file":"f","file_name":"  Voice Memo.m4a  ","mime":"audio/mp4","size":1,
    "artists":[{"id":"e","name":"   "},{"id":"f","name":" Ada Lovelace "}],
    "album":{"id":"a","title":"   ","artwork":"stube:music:artwork:\#(uuid)"}},
    {"id":"unnamed","title":"\t ","file":"f","file_name":"   ","mime":"audio/mpeg","size":1,
    "artists":[]}]}
    """#,
]

private let artwork = Data([0xff, 0xd8, 0xff, 0xd9])

private final class Fixture: URLProtocol, @unchecked Sendable {
    override class func canInit(with request: URLRequest) -> Bool { true }
    override class func canonicalRequest(for request: URLRequest) -> URLRequest { request }
    override func stopLoading() {}
    override func startLoading() {
        let url = request.url!
        let ok = request.value(forHTTPHeaderField: "Authorization") == "Bearer stube_pat_test"
        var data = Data()
        var headers = [String: String]()
        var status = 403
        if ok, let page = pages[url.absoluteString] {
            data = Data(page.utf8)
            status = 200
        } else if ok, url.path == "/api/music/v1/artwork/stube:music:artwork:\(uuid)",
            url.query == "size=600"
        {
            data = artwork
            headers = ["Content-Type": "image/jpeg"]
            status = 200
        } else if ok, let range = request.value(forHTTPHeaderField: "Range"), url.path.hasSuffix("/stream") {
            let parts = range.dropFirst(6).split(separator: "-").compactMap { Int($0) }
            let wav =
                Data([
                    82, 73, 70, 70, 164, 62, 0, 0, 87, 65, 86, 69, 102, 109, 116, 32, 16, 0, 0, 0,
                    1, 0, 1, 0, 64, 31, 0, 0, 128, 62, 0, 0, 2, 0, 16, 0, 100, 97, 116, 97, 128, 62, 0, 0,
                ])
                + Data(repeating: 0, count: 16000)
            let end = min(parts[1], wav.count - 1)
            status = 416
            if parts[0] <= end {
                data = wav.subdata(in: parts[0]..<(end + 1))
                headers = ["Content-Type": "audio/wav", "Content-Range": "bytes \(parts[0])-\(end)/\(wav.count)"]
                status = 206
            }
        }
        let response = HTTPURLResponse(url: url, statusCode: status, httpVersion: nil, headerFields: headers)!
        client?.urlProtocol(self, didReceive: response, cacheStoragePolicy: .notAllowed)
        client?.urlProtocol(self, didLoad: data)
        client?.urlProtocolDidFinishLoading(self)
    }
}

@MainActor @Test func playback() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    let connection = Connection(
        server: "https://home.invalid", read: { _ in nil }, save: { _, _ in }, oauth: OAuth()
    )
    connection.api = api
    let stream = Stream(api: api, route: .track("stube:music:track:\(uuid)"), connection: connection)
    defer { stream.stop() }
    let asset = try #require(stream.player.currentItem?.asset)
    let duration = try await asset.load(.duration)
    #expect(duration.seconds == 1)
    connection.playing = stream
    let denied = Stream(api: api, route: .video("stube:photos:asset:\(uuid)"), connection: connection)
    defer { denied.stop() }
    let video = try #require(denied.player.currentItem?.asset)
    _ = try? await video.load(.duration)
    #expect(connection.api == nil)
    #expect(stream.player.currentItem == nil)
}

@Test func libraryPages() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    let albums = try await api.page(.albums)
    #expect(albums.nextCursor == "a&b")
    #expect(albums.items.first?.cover == "b")
    #expect(albums.items.first?.count == 1)
    let album = try #require(albums.items.first?.id)
    let contents = try await api.page(.contents(album), cursor: albums.nextCursor)
    #expect(contents.items.map(\.kind) == ["video"])
    #expect(contents.nextCursor == nil)
    let music = try await api.page(.tracks)
    #expect(music.items.first?.displayTitle == "Track")
    #expect(music.items.first?.displayArtists == ["Artist"])
    #expect(music.items.first?.displayAlbum == "Album")
    #expect(music.items.first?.artists == ["Artist"])
    #expect(music.items.first?.album == "Album")
    #expect(music.items.first?.artwork == "stube:music:artwork:\(uuid)")
    let (image, response) = try await api.read(.artwork("stube:music:artwork:\(uuid)"))
    #expect(image == artwork)
    #expect(response.statusCode == 200)
    await #expect(throws: MediaError.denied) { try await api.page(.tracks, cursor: "unknown") }
    await #expect(throws: MediaError.invalid) { try await api.page(.contents("stube:photos:asset:\(uuid)")) }
    await #expect(throws: MediaError.denied) {
        _ = try await Media(
            server: "https://home.invalid", token: "stube_pat_wrong", config: config
        ).read(.artwork("stube:music:artwork:\(uuid)"))
    }
}

@Test func blankTrackDetailsUseFileNameAndDropEmptyLines() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    let music = try await api.page(.tracks, cursor: "blank")
    let named = try #require(music.items.first)
    #expect(named.displayTitle == "Voice Memo.m4a")
    #expect(named.displayArtists == ["Ada Lovelace"])
    #expect(named.displayAlbum == nil)
    #expect(named.displayTitle == named.displayTitle.trimmingCharacters(in: .whitespacesAndNewlines))
    let unnamed = try #require(music.items.dropFirst().first)
    #expect(unnamed.displayTitle == "Untitled")
    #expect(unnamed.displayArtists.isEmpty)
    #expect(unnamed.displayAlbum == nil)
}
