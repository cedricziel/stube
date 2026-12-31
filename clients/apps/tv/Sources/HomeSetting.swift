import Foundation
import Observation

/// Whether the home screen shows albums, and the album that somebody opened there.
@MainActor @Observable
final class HomeSetting {
    private(set) var on: Bool
    /// The album to open, and a count that starts the Photos tab over for each.
    var opening: HomeAlbum?
    private(set) var openings = 0
    private let home: HomeAlbums
    private let defaults: UserDefaults
    private let changed: () -> Void
    /// Ends reads that started before the last change.
    private var turn = 0

    init(home: HomeAlbums, defaults: UserDefaults, changed: @escaping () -> Void) {
        self.home = home
        self.defaults = defaults
        self.changed = changed
        on = defaults.bool(forKey: "homeAlbums")
    }

    func turn(on: Bool) {
        turn += 1
        self.on = on
        defaults.set(on, forKey: "homeAlbums")
        guard !on else { return }
        opening = nil
        home.clear()
        changed()
    }

    func refresh(
        albums: () async throws -> [Entry], picture: (String) async throws -> Data
    ) async throws {
        guard on else { return }
        let mine = turn
        var shown: [(id: String, title: String, picture: Data)] = []
        for album in try await albums() where shown.count < 8 {
            guard let cover = album.cover else { continue }
            do {
                guard let wide = HomeAlbums.wide(try await picture(cover)) else { continue }
                shown.append((album.id, album.displayTitle, wide))
            } catch MediaError.unavailable {
                continue
            }
        }
        guard on, mine == turn else { return }
        try home.show(shown)
        changed()
    }

    func open(_ link: URL) {
        guard on, let album = home.album(for: link) else { return }
        opening = album
        openings += 1
    }
}
