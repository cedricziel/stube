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
    #expect(throws: MediaError.invalid) { try api.request(.preview("../original")) }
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
    {"items":[{"id":"d","title":"Track","file":"f","file_name":"t.mp3","mime":"audio/mpeg","size":1,
    "artists":[{"id":"e","name":"Artist"}]}]}
    """#,
]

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
    #expect(music.items.first?.artists == ["Artist"])
    await #expect(throws: MediaError.denied) { try await api.page(.tracks, cursor: "unknown") }
    await #expect(throws: MediaError.invalid) { try await api.page(.contents("stube:photos:asset:\(uuid)")) }
}
