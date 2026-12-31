import Foundation
import StubeAPI
import os

enum MediaError: Error { case invalid, denied, unavailable }

struct Page {
    let items: [Entry]
    let nextCursor: String?
}

struct Entry: Identifiable {
    let id: String
    var title, cover, kind, takenLocal, album, artwork, fileName: String?
    var artists: [String] = []
    var count: Int64?
    /// One line about a Music album or artist, such as "2020 · 9 tracks".
    var details: String?
    var number: Int?
    var seconds: Double?
}

extension Entry {
    init(_ album: PhotosAlbumSummary) {
        self.init(id: album.id, title: album.title, cover: album.cover, count: album.count)
    }

    init(_ album: AlbumSummary) {
        self.init(
            id: album.id, title: album.title, artwork: album.artwork,
            details: Self.albumDetails(year: album.year, tracks: album.trackCount))
    }

    init(_ album: ArtistAlbum) {
        self.init(
            id: album.id, title: album.title, artwork: album.artwork,
            details: Self.albumDetails(year: album.year, tracks: album.trackCount))
    }

    init(_ artist: ArtistSummary) {
        let albums = artist.albumCount
        self.init(
            id: artist.id, title: artist.name, artwork: artist.artwork,
            details: albums == 0
                ? Self.trackCount(artist.trackCount) : albums == 1 ? "1 album" : "\(albums) albums")
    }

    private static func albumDetails(year: Int?, tracks: Int) -> String {
        (year.map { "\($0) · " } ?? "") + trackCount(tracks)
    }

    private static func trackCount(_ count: Int) -> String { count == 1 ? "1 track" : "\(count) tracks" }

    init(_ asset: PhotosTimelineBucketItem) {
        self.init(id: asset.id, kind: asset.kind, takenLocal: asset.takenLocal)
    }

    init(_ month: PhotosTimelineBucket) {
        self.init(id: month.key, title: Self.monthName(month.key), count: month.count)
    }

    /// "2026-12" in the viewer's language, or the key itself when it is no month.
    static func monthName(_ key: String, locale: Locale = .current) -> String {
        guard let date = try? Date("\(key)-01T00:00:00Z", strategy: .iso8601) else { return key }
        return date.formatted(
            Date.FormatStyle(locale: locale, timeZone: .gmt).month(.wide).year())
    }

    init(_ track: TrackSummary) {
        let title = track.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let album = track.album?.title.trimmingCharacters(in: .whitespacesAndNewlines)
        let fileName = track.fileName.trimmingCharacters(in: .whitespacesAndNewlines)
        let artists = track.artists.map { $0.name.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        self.init(
            id: track.id, title: title.isEmpty ? nil : title,
            album: album?.isEmpty == false ? album : nil,
            artwork: track.album?.artwork,
            fileName: fileName.isEmpty ? nil : fileName, artists: artists
        )
    }

    var displayTitle: String {
        for candidate in [title, fileName] {
            if let value = candidate?.trimmingCharacters(in: .whitespacesAndNewlines), !value.isEmpty {
                return value
            }
        }
        return String(localized: "Untitled")
    }

    var displayArtists: [String] {
        artists.map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }.filter { !$0.isEmpty }
    }

    var displayAlbum: String? {
        guard let album = album?.trimmingCharacters(in: .whitespacesAndNewlines), !album.isEmpty else {
            return nil
        }
        return album
    }
}

enum Listing: Hashable {
    case albums
    case contents(String)
    case months
    case month(String)
    case tracks
    case musicAlbums
    case artists
}

enum Route: Hashable {
    case preview(String)
    case thumb(String)
    case video(String)
    case track(String)
    case artwork(String)
}

private final class NoRedirect: NSObject, URLSessionTaskDelegate {
    func urlSession(
        _: URLSession, task _: URLSessionTask,
        willPerformHTTPRedirection _: HTTPURLResponse,
        newRequest _: URLRequest,
        completionHandler: @escaping @Sendable (URLRequest?) -> Void
    ) {
        completionHandler(nil)
    }
}

func privateSession(_ config: URLSessionConfiguration) -> URLSession {
    config.urlCache = nil
    config.httpCookieStorage = nil
    config.urlCredentialStorage = nil
    return URLSession(configuration: config, delegate: NoRedirect(), delegateQueue: nil)
}

final class Media: Sendable {
    private let active: OSAllocatedUnfairLock<StubeClient>
    private var client: StubeClient { active.withLock { $0 } }
    private let session: URLSession

    func replace(server: String, token: String) throws {
        let next = try StubeClient(origin: server, token: token, session: session)
        active.withLock { $0 = next }
    }

    init(server: String, token: String, config: URLSessionConfiguration = .ephemeral) throws {
        let session = privateSession(config)
        do {
            active = try OSAllocatedUnfairLock(
                initialState: StubeClient(origin: server, token: token, session: session)
            )
        } catch {
            session.invalidateAndCancel()
            throw MediaError.invalid
        }
        self.session = session
    }

    func close() { session.invalidateAndCancel() }

    /// The UUID of a full ID: Photos paths take it alone, Music's the full ID.
    private func local(_ id: String, _ prefix: String) throws -> String {
        let suffix = String(id.dropFirst(prefix.count))
        guard id.hasPrefix(prefix), UUID(uuidString: suffix) != nil else { throw MediaError.invalid }
        return suffix
    }

    func page(
        _ listing: Listing, cursor: String? = nil, search: TrackTitleSearch = .all
    ) async throws -> Page {
        try await answered {
            switch listing {
            case .albums:
                let page = try await client.listAlbums(filter: "all", cursor: cursor)
                return Page(items: page.items.map(Entry.init), nextCursor: page.nextCursor)
            case .contents(let id):
                let page = try await client.listAlbumAssets(id: local(id, "stube:photos:album:"), cursor: cursor)
                return Page(items: page.items.map(Entry.init), nextCursor: page.nextCursor)
            case .months:
                return Page(items: try await client.listTimelineBuckets().buckets.map(Entry.init), nextCursor: nil)
            case .month(let key):
                return Page(
                    items: try await client.getTimelineBucket(key: key).items.map(Entry.init), nextCursor: nil)
            case .tracks:
                let page = try await client.listTracks(cursor: cursor, q: search.title, sort: "title")
                return Page(items: page.items.map(Entry.init), nextCursor: page.nextCursor)
            case .artists:
                let page = try await client.listArtists(cursor: cursor)
                return Page(items: page.items.map(Entry.init), nextCursor: page.nextCursor)
            case .musicAlbums:
                let page = try await client.listMusicAlbums(cursor: cursor, sort: "title")
                return Page(items: page.items.map(Entry.init), nextCursor: page.nextCursor)
            }
        }
    }

    func album(_ id: String) async throws -> MusicAlbum {
        _ = try local(id, "stube:music:album:")
        return try await answered { MusicAlbum(try await client.getMusicAlbum(id: id)) }
    }

    func lyrics(_ id: String) async throws -> Lyrics? {
        _ = try local(id, "stube:music:track:")
        return try await answered { Lyrics(try await client.getTrackLyrics(id: id)) }
    }

    func artist(_ id: String) async throws -> MusicArtist {
        _ = try local(id, "stube:music:artist:")
        return try await answered { MusicArtist(try await client.getArtist(id: id)) }
    }

    private func answered<Answer>(_ read: () async throws -> Answer) async throws -> Answer {
        do {
            return try await read()
        } catch let refusal as StubeResponseError {
            try Self.validate(refusal.status, ranged: false)
            throw MediaError.unavailable
        }
    }

    func request(_ route: Route) throws -> URLRequest {
        func asset(_ id: String) throws -> String { try local(id, "stube:photos:asset:") }
        switch route {
        case .preview(let id): return try client.getAssetThumbnailRequest(id: asset(id), variant: "preview")
        case .thumb(let id): return try client.getAssetThumbnailRequest(id: asset(id), variant: "thumb")
        case .video(let id): return try client.getAssetOriginalRequest(id: asset(id))
        case .track(let id):
            _ = try local(id, "stube:music:track:")
            return try client.streamTrackRequest(id: id)
        case .artwork(let id):
            _ = try local(id, "stube:music:artwork:")
            return try client.getMusicArtworkRequest(id: id, size: 600)
        }
    }

    static func validate(_ status: Int, ranged: Bool) throws {
        if status == 401 || status == 403 { throw MediaError.denied }
        guard status == (ranged ? 206 : 200) else { throw MediaError.unavailable }
    }

    static func total(_ header: String, offset: Int64, count: Int) throws -> Int64 {
        let (end, overflow) = offset.addingReportingOverflow(Int64(count))
        let prefix = "bytes \(offset)-\(end &- 1)/"
        guard !overflow, count > 0, header.hasPrefix(prefix),
            let size = Int64(header.dropFirst(prefix.count)), size >= end
        else { throw MediaError.unavailable }
        return size
    }

    func read(_ route: Route, range: Range<Int64>? = nil) async throws -> (Data, HTTPURLResponse) {
        var request = try request(route)
        if let range {
            request.setValue("bytes=\(range.lowerBound)-\(range.upperBound - 1)", forHTTPHeaderField: "Range")
        }
        let (data, response) = try await session.data(for: request)
        try Task.checkCancellation()
        guard let http = response as? HTTPURLResponse else { throw MediaError.unavailable }
        try Self.validate(http.statusCode, ranged: range != nil)
        return (data, http)
    }
}
