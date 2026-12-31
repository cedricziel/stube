import Foundation
import StubeAPI

/// An opened Music album: its tracks by disc, each carrying the album's title and cover.
struct MusicAlbum {
    struct Side: Identifiable {
        let id: Int
        let title: String
        let tracks: [Entry]
    }

    let discs: [Side]
    var tracks: [Entry] { discs.flatMap(\.tracks) }

    init(_ album: AlbumDetail) {
        discs = album.discs.enumerated().map { index, disc in
            let subtitle = disc.subtitle?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
            return Side(
                id: index, title: "Disc \(disc.number)" + (subtitle.isEmpty ? "" : " · \(subtitle)"),
                tracks: disc.tracks.map { track in
                    Entry(
                        id: track.id, title: track.title, album: album.title, artwork: album.artwork,
                        artists: track.artists.map(\.name), number: track.trackNumber,
                        seconds: track.durationMs.map { Double($0) / 1000 })
                })
        }
    }
}

/// An opened Music artist: their own albums, then those they appear on.
struct MusicArtist {
    let albums: [Entry]
    let appearsOn: [Entry]

    init(_ artist: ArtistDetail) {
        albums = artist.albums.map(Entry.init)
        appearsOn = artist.appearsOn.map(Entry.init)
    }
}

/// The tracks that play one after another, and which of them is on.
struct TrackQueue {
    let tracks: [Entry]
    private(set) var index: Int

    init(tracks: [Entry], start: Int = 0) {
        self.tracks = tracks
        index = tracks.indices.contains(start) ? start : 0
    }

    var current: Entry? { tracks.indices.contains(index) ? tracks[index] : nil }
    var hasNext: Bool { index + 1 < tracks.count }
    var hasPrevious: Bool { index > 0 }

    mutating func goForward() -> Bool {
        guard hasNext else { return false }
        index += 1
        return true
    }

    /// False when the current track should restart instead.
    mutating func goBack(after elapsed: Double) -> Bool {
        guard hasPrevious, elapsed <= 3 else { return false }
        index -= 1
        return true
    }
}
