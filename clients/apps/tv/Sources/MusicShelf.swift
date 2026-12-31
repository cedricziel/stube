#if os(tvOS)
    import SwiftUI

    /// The Music tab: albums by cover, or every track with title search.
    struct MusicShelf: View {
        private enum Part: String, CaseIterable {
            case albums = "Albums"
            case tracks = "Tracks"
        }

        let api: Media
        let connection: Connection
        @State private var part = Part.albums
        @State private var albums = TrackBrowser()

        var body: some View {
            VStack(spacing: 24) {
                Picker("Show", selection: $part) {
                    ForEach(Part.allCases, id: \.self) { Text($0.rawValue) }
                }
                .pickerStyle(.segmented)
                .frame(maxWidth: 640)
                // Full width, so that Up from any cover lands here and not on the tab bar.
                .frame(maxWidth: .infinity)
                .focusSection()
                switch part {
                case .albums:
                    MusicPages(
                        api: api, connection: connection, listing: .musicAlbums, minimum: 300, empty: "No albums",
                        browser: $albums
                    ) { album in
                        NavigationLink {
                            MusicAlbumPage(api: api, connection: connection, album: album)
                        } label: {
                            MusicCover(api: api, entry: album)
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
            if let details = entry.albumDetails {
                Text(details).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
        }
    }

    /// One album: its cover beside the tracks, which play in order from the one selected.
    struct MusicAlbumPage: View {
        let api: Media
        let connection: Connection
        let album: Entry
        @State private var opened: MusicAlbum?
        @State private var failed = false
        @State private var attempt = 0

        var body: some View {
            HStack(alignment: .top, spacing: 80) {
                VStack(alignment: .leading, spacing: 24) {
                    TrackArtwork(api: api, artwork: album.artwork)
                        .frame(width: 520, height: 520)
                        .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
                        .accessibilityHidden(true)
                    Text(album.displayTitle).font(.title2.bold()).lineLimit(2)
                    if let details = album.albumDetails {
                        Text(details).foregroundStyle(.secondary)
                    }
                }
                .frame(width: 520)
                content.frame(maxWidth: .infinity)
            }
            .toolbar(.hidden, for: .tabBar)
            .task(id: attempt) { await load() }
        }

        @ViewBuilder private var content: some View {
            if let opened, !opened.tracks.isEmpty {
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
            } else if failed {
                VStack(spacing: 24) {
                    Text("Couldn’t load this album.")
                    Button("Try again") { attempt += 1 }
                }
            } else if opened != nil {
                Text("This album is empty")
            } else {
                ProgressView()
            }
        }

        private func link(_ tracks: [Entry], start: Int, @ViewBuilder label: () -> some View) -> some View {
            NavigationLink {
                NowPlaying(api: api, tracks: tracks, start: start, connection: connection)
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

        private func load() async {
            guard opened == nil else { return }
            failed = false
            do {
                opened = try await api.album(album.id)
            } catch MediaError.denied {
                if !Task.isCancelled { connection.denied(api) }
            } catch {
                if !Task.isCancelled { failed = true }
            }
        }
    }
#endif
