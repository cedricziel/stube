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
        artwork.url?.absoluteString
            == "https://home.example/api/music/v1/artwork/stube:music:artwork:\(uuid)?size=600"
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
    "https://home.invalid/api/music/v1/tracks?q=blue%2050%25%20north&sort=title": #"""
    {"items":[{"id":"match","title":"Blue 50% North","file":"f","file_name":"b.mp3","mime":"audio/mpeg",
    "size":1,"artists":[]}],"next_cursor":"next"}
    """#,
    "https://home.invalid/api/music/v1/tracks?cursor=next&q=blue%2050%25%20north&sort=title": #"""
    {"items":[{"id":"match2","title":"Blue 50% North Live","file":"f","file_name":"b2.mp3","mime":"audio/mpeg",
    "size":1,"artists":[]}],"next_cursor":null}
    """#,
    "https://home.invalid/api/photos/v1/timeline/buckets": #"""
    {"buckets":[{"key":"2026-12","count":2,"etag":"a"},{"key":"2025-01","count":1,"etag":"b"}]}
    """#,
    "https://home.invalid/api/photos/v1/timeline/buckets/2026-12": #"""
    {"items":[{"id":"p","kind":"photo","taken_local":"2026-12-24T18:00:00","favourite":false,"archived":false,
    "thumb_v":"1","has_motion":false},{"id":"v","kind":"video","taken_local":"2026-12-24T17:00:00",
    "favourite":false,"archived":false,"thumb_v":"1","has_motion":false}]}
    """#,
    "https://home.invalid/api/music/v1/tracks/stube:music:track:\(uuid)/lyrics": #"""
    {"lang":"en","unsynced":"plain","synced":[{"start_ms":4000,"text":"Second"},{"start_ms":1500,"text":" First "},
    {"start_ms":6000,"text":""}]}
    """#,
    "https://home.invalid/api/music/v1/tracks/stube:music:track:01903111-1111-7111-8111-111111111112/lyrics": #"""
    {"unsynced":"One\r\ntwo\n\n\n three \n","synced":[]}
    """#,
    "https://home.invalid/api/music/v1/tracks/stube:music:track:01903111-1111-7111-8111-111111111113/lyrics": #"""
    {"unsynced":"  \n ","synced":[{"start_ms":0,"text":" "}]}
    """#,
    "https://home.invalid/api/music/v1/artists": #"""
    {"items":[{"id":"stube:music:artist:\#(uuid)","name":" Ada ","album_count":2,"track_count":9},
    {"id":"guest","name":"Low Lanterns","album_count":0,"track_count":1}]}
    """#,
    "https://home.invalid/api/music/v1/artists/stube:music:artist:\(uuid)": #"""
    {"id":"stube:music:artist:\#(uuid)","name":" Ada ","album_count":2,"track_count":9,
    "albums":[{"id":"own","title":" Tides ","track_count":8,"year":2020,"artwork":"stube:music:artwork:\#(uuid)"}],
    "appears_on":[{"id":"other","title":"Mixed","track_count":1}]}
    """#,
    "https://home.invalid/api/music/v1/albums?sort=title": #"""
    {"items":[{"id":"stube:music:album:\#(uuid)","title":" Tides ","artwork":"stube:music:artwork:\#(uuid)",
    "compilation":false,"duration_ms":3000,"track_count":3,"year":2020}],"next_cursor":"more"}
    """#,
    "https://home.invalid/api/music/v1/albums?cursor=more&sort=title": #"""
    {"items":[{"id":"second","title":"Untold","compilation":true,"duration_ms":1,"track_count":1}]}
    """#,
    "https://home.invalid/api/music/v1/albums/stube:music:album:\(uuid)": #"""
    {"id":"stube:music:album:\#(uuid)","title":" Tides ","artwork":"stube:music:artwork:\#(uuid)",
    "compilation":false,"duration_ms":3000,"track_count":3,"year":2020,"discs":[
    {"number":1,"tracks":[
    {"id":"one","title":"Ebb","track_number":1,"duration_ms":61000,"artists":[{"id":"e","name":"Ada"}]},
    {"id":"two","title":"Flow","artists":[]}]},
    {"number":2,"subtitle":" Live ","tracks":[{"id":"three","title":"Shore","track_number":1,"artists":[]}]}]}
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

@MainActor
private func makeConnection(_ api: Media) -> Connection {
    let connection = Connection(
        server: "https://home.invalid", read: { _ in nil }, save: { _, _ in }, oauth: OAuth()
    )
    connection.api = api
    return connection
}

@MainActor
private func makeTrackStream() throws -> (Media, Connection, TVMedia.Stream) {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    let connection = makeConnection(api)
    let stream = TVMedia.Stream(
        api: api, route: .track("stube:music:track:\(uuid)"), connection: connection
    )
    return (api, connection, stream)
}

@MainActor
private func wait(_ condition: @MainActor () -> Bool) async -> Bool {
    let clock = ContinuousClock()
    let deadline = clock.now + .seconds(10)
    while !condition() {
        if clock.now >= deadline { return false }
        try? await Task.sleep(for: .milliseconds(20))
    }
    return true
}

@Test func unavailableDurationDisablesSeeking() {
    for value in [nil, Double.nan, .infinity, -.infinity, 0, -1] as [Double?] {
        var progress = TrackProgress(duration: value)
        #expect(progress.duration == nil)
        #expect(progress.seek(by: 10) == nil)
        #expect(progress.elapsed == 0)
        progress.update(elapsed: .nan)
        #expect(progress.elapsed == 0 && progress.elapsed.isFinite)
    }
}

@MainActor @Test func finiteProgressTracksPlaybackAndPause() async throws {
    let (api, _, stream) = try makeTrackStream()
    defer {
        stream.stop()
        api.close()
    }
    try #require(await wait { stream.duration == 1 })
    #expect(stream.elapsed == 0)
    #expect(!stream.isPlaying && !stream.ended)

    stream.play()
    #expect(stream.isPlaying)
    #expect(await wait { stream.elapsed > 0.05 })
    #expect(stream.elapsed.isFinite && stream.elapsed >= 0 && stream.elapsed <= 1)

    stream.togglePlayback()
    #expect(!stream.isPlaying)
    #expect(await wait { stream.player.timeControlStatus == .paused })
    let paused = stream.elapsed

    stream.togglePlayback()
    #expect(stream.isPlaying)
    #expect(await wait { stream.elapsed > paused })
    #expect(stream.elapsed <= 1)
}

@MainActor @Test func seekingIsBoundedAndIgnoresInvalidDuration() async throws {
    let (api, _, stream) = try makeTrackStream()
    defer {
        stream.stop()
        api.close()
    }
    try #require(await wait { stream.duration == 1 })

    stream.skip(seconds: 10)
    #expect(stream.elapsed == 1)
    #expect(stream.ended && !stream.isPlaying)
    stream.skip(seconds: -10)
    let item = try #require(stream.player.currentItem)
    NotificationCenter.default.post(name: .AVPlayerItemDidPlayToEndTime, object: item)
    #expect(stream.elapsed == 0)
    #expect(!stream.ended)
    stream.skip(seconds: 0.25)
    #expect(stream.elapsed == 0.25)
    stream.skip(seconds: .nan)
    #expect(stream.elapsed == 0.25)

    var progress = TrackProgress(duration: 1)
    progress.update(elapsed: 0.5)
    #expect(progress.seek(by: 10) == 1)
    #expect(progress.seek(by: -10) == 0)
    #expect(progress.seek(by: .infinity) == nil)
}

@MainActor @Test func endAndReplayRestartFromBeginning() async throws {
    let (api, _, stream) = try makeTrackStream()
    defer {
        stream.stop()
        api.close()
    }
    try #require(await wait { stream.duration == 1 })
    stream.play()
    try #require(await wait { stream.ended })
    #expect(!stream.isPlaying)
    #expect(stream.elapsed == 1)

    stream.togglePlayback()
    #expect(!stream.ended && stream.isPlaying)
    #expect(stream.elapsed == 0)
    #expect(await wait { stream.elapsed > 0.05 })
    #expect(stream.elapsed <= 1)
}

@MainActor @Test func stoppingCleansEveryObservation() async throws {
    let (api, connection, stream) = try makeTrackStream()
    defer { api.close() }
    try #require(await wait { stream.duration == 1 })
    stream.play()
    #expect(await wait { stream.elapsed > 0.05 })
    let item = try #require(stream.player.currentItem)

    stream.stop()
    #expect(stream.player.currentItem == nil)
    #expect(!stream.isPlaying && !stream.ended)
    #expect(stream.elapsed == 0 && stream.duration == nil)
    #expect(connection.playing == nil)

    NotificationCenter.default.post(name: .AVPlayerItemDidPlayToEndTime, object: item)
    await Task.yield()
    #expect(!stream.ended && stream.elapsed == 0)
}

@MainActor @Test func backgroundAndSignOutStopPlayback() async throws {
    let (api, connection, stream) = try makeTrackStream()
    defer { api.close() }
    try #require(await wait { stream.duration == 1 })
    stream.play()
    #expect(await wait { stream.elapsed > 0.05 })
    connection.suspend()
    #expect(connection.api == nil)
    #expect(stream.player.currentItem == nil && !stream.isPlaying)
    #expect(stream.elapsed == 0 && stream.duration == nil)

    let (secondAPI, secondConnection, second) = try makeTrackStream()
    defer { secondAPI.close() }
    try #require(await wait { second.duration == 1 })
    second.play()
    #expect(await wait { second.elapsed > 0.05 })
    await secondConnection.signOut()
    #expect(secondConnection.api == nil)
    #expect(second.player.currentItem == nil && !second.isPlaying)
    #expect(second.elapsed == 0 && second.duration == nil)
}

@MainActor @Test func playback() async throws {
    let (api, connection, stream) = try makeTrackStream()
    defer {
        stream.stop()
        api.close()
    }
    let asset = try #require(stream.player.currentItem?.asset)
    let duration = try await asset.load(.duration)
    #expect(duration.seconds == 1)
    stream.play()
    let denied = Stream(api: api, route: .video("stube:photos:asset:\(uuid)"), connection: connection)
    defer { denied.stop() }
    denied.togglePlayback()
    denied.skip(seconds: 10)
    #expect(connection.playing === stream)
    #expect(denied.duration == nil && denied.elapsed == 0 && !denied.isPlaying)
    let video = try #require(denied.player.currentItem?.asset)
    _ = try? await video.load(.duration)
    #expect(connection.api == nil)
    #expect(stream.player.currentItem == nil)
    #expect(!stream.isPlaying && stream.elapsed == 0 && stream.duration == nil)
    #expect(connection.playing == nil)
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

@Test func trackTitleSearchSendsTrimmedQueryAndPages() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    let search = TrackTitleSearch("  blue 50% north  ")
    #expect(search.title == "blue 50% north")
    #expect(TrackTitleSearch(" \n\t ").title == nil)
    #expect(TrackTitleSearch(" \n\t ") == .all)
    let all = try await api.page(.tracks)
    #expect(all.items.first?.id == "d")
    let cleared = try await api.page(.tracks, search: TrackTitleSearch("   "))
    #expect(cleared.items.map(\.id) == all.items.map(\.id))
    let first = try await api.page(.tracks, search: search)
    #expect(first.items.first?.id == "match")
    #expect(first.nextCursor == "next")
    let second = try await api.page(.tracks, cursor: first.nextCursor, search: search)
    #expect(second.items.first?.id == "match2")
    #expect(second.nextCursor == nil)
    let albums = try await api.page(.albums)
    #expect(albums.items.first?.id == "stube:photos:album:\(uuid)")
    await #expect(throws: MediaError.denied) {
        _ = try await api.page(.tracks, search: TrackTitleSearch("denied"))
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

private let albumTracks = (1...3).map {
    Entry(id: "stube:music:track:01903111-1111-7111-8111-11111111111\($0)", title: "Track \($0)")
}

@MainActor
private func makeAlbumStream(start: Int = 0) throws -> (Media, Connection, TVMedia.Stream) {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    let connection = makeConnection(api)
    let stream = TVMedia.Stream(
        api: api, queue: TrackQueue(tracks: albumTracks, start: start), connection: connection)
    return (api, connection, stream)
}

@Test func musicAlbumKeepsDiscOrder() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    let page = try await api.page(.musicAlbums)
    #expect(page.items.first?.displayTitle == "Tides")
    #expect(page.items.first?.details == "2020 · 3 tracks")
    let more = try await api.page(.musicAlbums, cursor: page.nextCursor)
    #expect(more.items.map(\.details) == ["1 track"] && more.nextCursor == nil)

    let album = try await api.album(try #require(page.items.first?.id))
    #expect(album.tracks.map(\.id) == ["one", "two", "three"])
    #expect(album.discs.map(\.title) == ["Disc 1", "Disc 2 · Live"])
    #expect(album.tracks.allSatisfy { $0.displayAlbum == "Tides" })
    #expect(album.tracks.allSatisfy { $0.artwork == "stube:music:artwork:\(uuid)" })
    #expect(album.tracks.map(\.seconds) == [61, nil, nil])
    await #expect(throws: MediaError.invalid) { try await api.album("stube:music:track:\(uuid)") }
    await #expect(throws: MediaError.denied) {
        try await api.album("stube:music:album:01903111-1111-7111-8111-111111111119")
    }
}

@Test func monthsOpenTheirPhotos() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    let months = try await api.page(.months)
    #expect(months.items.map(\.id) == ["2026-12", "2025-01"] && months.nextCursor == nil)
    #expect(months.items.map(\.count) == [2, 1])
    let english = Locale(identifier: "en_GB")
    #expect(Entry.monthName("2026-12", locale: english) == "December 2026")
    #expect(Entry.monthName("2025-01", locale: english) == "January 2025")
    #expect(Entry.monthName("undated", locale: english) == "undated")

    let month = try await api.page(.month("2026-12"))
    #expect(month.items.map(\.kind) == ["photo", "video"] && month.nextCursor == nil)
    await #expect(throws: MediaError.denied) { try await api.page(.month("2025-01")) }
}

private func lyrics(_ id: String) async throws -> Lyrics? {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    return try await api.lyrics(id)
}

@Test func timedLyricsFollowPlayback() async throws {
    let timed = try #require(try await lyrics("stube:music:track:\(uuid)"))
    #expect(timed.timed && timed.lines.map(\.text) == ["First", "Second", ""])
    #expect(timed.current(at: 0) == nil)
    #expect(timed.current(at: 1.5) == 0 && timed.current(at: 3.9) == 0)
    #expect(timed.current(at: 4) == 1 && timed.current(at: 60) == 2)
    await #expect(throws: MediaError.invalid) { try await lyrics("stube:music:album:\(uuid)") }
    await #expect(throws: MediaError.denied) {
        try await lyrics("stube:music:track:01903111-1111-7111-8111-111111111119")
    }
}

@Test func plainLyricsSplitIntoVerses() async throws {
    let plain = try #require(try await lyrics(albumTracks[1].id))
    #expect(!plain.timed && plain.lines.map(\.text) == ["One\ntwo", "three"])
    #expect(plain.current(at: 5) == nil)
}

@Test func trackWithoutLyricsHasNone() async throws {
    #expect(try await lyrics(albumTracks[2].id) == nil)
}

@Test func artistListsAlbumsAndAppearances() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    defer { api.close() }
    let page = try await api.page(.artists)
    #expect(page.items.map(\.displayTitle) == ["Ada", "Low Lanterns"])
    #expect(page.items.map(\.details) == ["2 albums", "1 track"])

    let artist = try await api.artist(try #require(page.items.first?.id))
    #expect(artist.albums.map(\.displayTitle) == ["Tides"])
    #expect(artist.albums.first?.details == "2020 · 8 tracks")
    #expect(artist.albums.first?.artwork == "stube:music:artwork:\(uuid)")
    #expect(artist.appearsOn.map(\.id) == ["other"])
    await #expect(throws: MediaError.invalid) { try await api.artist("stube:music:album:\(uuid)") }
    await #expect(throws: MediaError.denied) {
        try await api.artist("stube:music:artist:01903111-1111-7111-8111-111111111119")
    }
}

@MainActor @Test func albumPlaysToTheEnd() async throws {
    let (api, _, stream) = try makeAlbumStream(start: 1)
    defer {
        stream.stop()
        api.close()
    }
    stream.play()
    #expect(stream.track?.title == "Track 2")
    try #require(await wait { stream.track?.title == "Track 3" })
    #expect(stream.isPlaying && !stream.ended)
    try #require(await wait { stream.ended })
    #expect(stream.track?.title == "Track 3" && !stream.isPlaying && !stream.hasNext)
}

@MainActor @Test func nextAndPreviousStayInTheAlbum() async throws {
    let (api, connection, stream) = try makeAlbumStream()
    defer {
        stream.stop()
        api.close()
    }
    #expect(stream.hasNext && !stream.hasPrevious)
    let first = try #require(stream.player.currentItem)
    stream.next()
    NotificationCenter.default.post(name: .AVPlayerItemDidPlayToEndTime, object: first)
    #expect(stream.track?.title == "Track 2" && stream.elapsed == 0 && stream.isPlaying)
    stream.previous()
    #expect(stream.track?.title == "Track 1")
    stream.next()
    stream.next()
    stream.next()
    #expect(stream.track?.title == "Track 3")
    try #require(await wait { stream.duration == 1 })
    #expect(!stream.failed)

    var late = TrackQueue(tracks: albumTracks, start: 1)
    #expect(!late.goBack(after: 4) && late.index == 1)
    #expect(late.goBack(after: 2) && late.index == 0)
    #expect(!late.goBack(after: 2) && late.index == 0)

    connection.suspend()
    stream.next()
    #expect(stream.player.currentItem == nil && !stream.isPlaying)
}

@MainActor @Test func singleTrackHasNoNeighbours() async throws {
    let (api, _, stream) = try makeTrackStream()
    defer {
        stream.stop()
        api.close()
    }
    #expect(stream.track == nil && !stream.hasNext && !stream.hasPrevious)
    stream.next()
    #expect(!stream.isPlaying)
}

@MainActor @Test func musicOutlivesNowPlaying() async throws {
    let config = URLSessionConfiguration.ephemeral
    config.protocolClasses = [Fixture.self]
    let api = try Media(server: "https://home.invalid", token: "stube_pat_test", config: config)
    let connection = makeConnection(api)
    connection.play(TrackQueue(tracks: albumTracks))
    let first = try #require(connection.music)
    try #require(await wait { first.elapsed > 0.05 })

    let video = Stream(api: api, route: .track("stube:music:track:\(uuid)"), connection: connection)
    video.play()
    #expect(await wait { !first.isPlaying })
    video.stop()
    #expect(connection.music === first && first.player.currentItem != nil)
    first.togglePlayback()
    #expect(first.isPlaying && connection.playing === first)

    connection.play(TrackQueue(tracks: albumTracks, start: 2))
    let second = try #require(connection.music)
    #expect(first.player.currentItem == nil && !first.isPlaying)
    #expect(second.track?.title == "Track 3" && second.isPlaying)

    // A paused album is no longer the one playing, but leaves with the session too.
    let other = Stream(api: api, route: .track("stube:music:track:\(uuid)"), connection: connection)
    other.play()
    connection.suspend()
    #expect(connection.music == nil && second.player.currentItem == nil && other.player.currentItem == nil)
}
