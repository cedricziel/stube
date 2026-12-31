#if os(tvOS)
    import SwiftUI

    /// The Music tab: albums by cover, artists, or every track with title search.
    struct MusicShelf: View {
        private enum Part: String, CaseIterable {
            case albums = "Albums"
            case artists = "Artists"
            case tracks = "Tracks"
        }

        let api: Media
        let connection: Connection
        @State private var part = Part.albums
        @State private var albums = TrackBrowser()
        @State private var artists = TrackBrowser()

        var body: some View {
            VStack(spacing: 24) {
                Picker("Show", selection: $part) {
                    ForEach(Part.allCases, id: \.self) { Text($0.rawValue) }
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 640)
                // Full width, so that Up from any cover lands here and not on the tab bar.
                .frame(maxWidth: .infinity)
                .overlay(alignment: .trailing) {
                    if let music = connection.music {
                        NowPlayingLink(api: api, connection: connection, stream: music).frame(maxWidth: 440)
                    }
                }
                .focusSection()
                switch part {
                case .albums:
                    MusicPages(
                        api: api, connection: connection, listing: .musicAlbums, minimum: 300, empty: "No albums",
                        browser: $albums
                    ) { album in
                        AlbumLink(api: api, connection: connection, album: album)
                    }
                case .artists:
                    MusicPages(
                        api: api, connection: connection, listing: .artists, minimum: 300, empty: "No artists",
                        browser: $artists
                    ) { artist in
                        NavigationLink {
                            MusicArtistPage(api: api, connection: connection, artist: artist)
                        } label: {
                            MusicCover(api: api, entry: artist)
                        }
                        .buttonStyle(.borderless)
                    }
                case .tracks:
                    TracksShelf(api: api, connection: connection)
                }
            }
        }
    }

    /// A square cover with its title and one line below it.
    struct MusicCover: View {
        let api: Media
        let entry: Entry

        var body: some View {
            TrackArtwork(api: api, artwork: entry.artwork)
                .aspectRatio(1, contentMode: .fit)
                .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                .hoverEffect(.highlight)
                .accessibilityHidden(true)
            Text(entry.displayTitle).lineLimit(1)
            if let details = entry.details {
                Text(details).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }

    struct AlbumLink: View {
        let api: Media
        let connection: Connection
        let album: Entry

        var body: some View {
            NavigationLink {
                MusicAlbumPage(api: api, connection: connection, album: album)
            } label: {
                MusicCover(api: api, entry: album)
            }
            .buttonStyle(.borderless)
        }
    }

    /// Reads one album or artist when its page opens, and offers another try when that fails.
    struct MusicDetail<Value, Content: View>: View {
        let api: Media
        let connection: Connection
        let failure: String
        let read: () async throws -> Value
        @ViewBuilder let content: (Value) -> Content
        @State private var value: Value?
        @State private var failed = false
        @State private var attempt = 0

        var body: some View {
            Group {
                if let value {
                    content(value)
                } else if failed {
                    VStack(spacing: 24) {
                        Text(failure)
                        Button("Try again") { attempt += 1 }
                    }
                } else {
                    ProgressView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .task(id: attempt) { await load() }
        }

        private func load() async {
            guard value == nil else { return }
            failed = false
            do {
                value = try await read()
            } catch MediaError.denied {
                if !Task.isCancelled { connection.denied(api) }
            } catch {
                if !Task.isCancelled { failed = true }
            }
        }
    }

    /// One artist: their own albums, then those they appear on.
    struct MusicArtistPage: View {
        let api: Media
        let connection: Connection
        let artist: Entry

        var body: some View {
            MusicDetail(api: api, connection: connection, failure: "Couldn’t load this artist.") {
                try await api.artist(artist.id)
            } content: { opened in
                ScrollView {
                    VStack(alignment: .leading, spacing: 32) {
                        Text(artist.displayTitle).font(.title2.bold())
                        if !opened.albums.isEmpty { grid(opened.albums) }
                        if !opened.appearsOn.isEmpty {
                            Text("Appears on").font(.headline).foregroundStyle(.secondary)
                            grid(opened.appearsOn)
                        }
                        if opened.albums.isEmpty && opened.appearsOn.isEmpty { Text("No albums") }
                    }
                    .padding()
                }
            }
            .toolbar(.hidden, for: .tabBar)
        }

        private func grid(_ albums: [Entry]) -> some View {
            LazyVGrid(columns: [.init(.adaptive(minimum: 300), spacing: 48)], spacing: 48) {
                ForEach(albums) { AlbumLink(api: api, connection: connection, album: $0) }
            }
            .focusSection()
        }
    }

    /// One album: its cover beside the tracks, which play in order from the one selected.
    struct MusicAlbumPage: View {
        let api: Media
        let connection: Connection
        let album: Entry

        var body: some View {
            HStack(alignment: .top, spacing: 80) {
                VStack(alignment: .leading, spacing: 24) {
                    TrackArtwork(api: api, artwork: album.artwork)
                        .frame(width: 520, height: 520)
                        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
                        .accessibilityHidden(true)
                    Text(album.displayTitle).font(.title2.bold()).lineLimit(2)
                    if let details = album.details {
                        Text(details).foregroundStyle(.secondary)
                    }
                }
                .frame(width: 520)
                MusicDetail(api: api, connection: connection, failure: "Couldn’t load this album.") {
                    try await api.album(album.id)
                } content: {
                    tracks($0)
                }
            }
            .toolbar(.hidden, for: .tabBar)
        }

        @ViewBuilder private func tracks(_ opened: MusicAlbum) -> some View {
            if opened.tracks.isEmpty {
                Text("This album is empty")
            } else {
                ScrollView {
                    LazyVStack(alignment: .leading, spacing: 16) {
                        link(opened.tracks, start: 0) { Label("Play", systemImage: "play.fill") }
                        ForEach(opened.discs) { disc in
                            if opened.discs.count > 1 {
                                Text(disc.title).font(.headline).foregroundStyle(.secondary).padding(.top, 24)
                            }
                            ForEach(disc.tracks) { track in
                                link(opened.tracks, start: opened.tracks.firstIndex { $0.id == track.id } ?? 0) {
                                    row(track)
                                }
                            }
                        }
                    }
                    .padding(40)
                }
                .scrollClipDisabled()
            }
        }

        private func link(_ tracks: [Entry], start: Int, @ViewBuilder label: () -> some View) -> some View {
            NavigationLink {
                NowPlaying(api: api, connection: connection, queue: TrackQueue(tracks: tracks, start: start))
            } label: {
                label()
            }
        }

        private func row(_ track: Entry) -> some View {
            HStack(spacing: 24) {
                Text(track.number.map(String.init) ?? "")
                    .monospacedDigit()
                    .frame(width: 56, alignment: .trailing)
                VStack(alignment: .leading) {
                    Text(track.displayTitle).lineLimit(1)
                    if !track.displayArtists.isEmpty {
                        Text(track.displayArtists.joined(separator: ", ")).font(.caption).lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
                if let seconds = track.seconds {
                    let time = PlaybackTime(seconds)
                    Text(time.clock).monospacedDigit().accessibilityLabel(time.spoken())
                }
            }
            .accessibilityElement(children: .combine)
        }
    }
#endif
