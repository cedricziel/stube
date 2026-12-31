#if os(tvOS)
    import SwiftUI
    import UIKit

    /// Shows the session's music, after starting `queue` when it is given. Leaving the screen keeps it on.
    struct NowPlaying: View {
        let api: Media
        let connection: Connection
        var queue: TrackQueue?
        @State private var started = false

        var body: some View {
            ZStack {
                // An empty view would never appear, so the queue would not start.
                Color.black.ignoresSafeArea()
                if let stream = connection.music { Player(api: api, connection: connection, stream: stream) }
            }
            .toolbar(.hidden, for: .tabBar)
            .onAppear {
                if let queue, !started { connection.play(queue) }
                started = true
            }
        }
    }

    /// The way back to the music from the Music tab.
    struct NowPlayingLink: View {
        let api: Media
        let connection: Connection
        @ObservedObject var stream: Stream

        var body: some View {
            NavigationLink {
                NowPlaying(api: api, connection: connection)
            } label: {
                Label(stream.track?.displayTitle ?? "", systemImage: icon).lineLimit(1)
            }
            .accessibilityLabel("Now Playing, \(stream.track?.displayTitle ?? "")")
        }

        private var icon: String {
            stream.failed ? "exclamationmark.triangle" : stream.isPlaying ? "speaker.wave.2.fill" : "pause.fill"
        }
    }

    /// Full-screen audio player for one track or a whole album: artwork, credits, progress and transport.
    private struct Player: View {
        let api: Media
        let connection: Connection
        @ObservedObject var stream: Stream
        @State private var lyrics: Lyrics?
        @State private var reading = false
        @State private var backdrop: UIImage?
        @FocusState private var playFocused: Bool

        var body: some View {
            ZStack {
                backdropView.ignoresSafeArea()
                if stream.failed {
                    ContentUnavailableView {
                        Label("Can’t play this track", systemImage: "play.slash")
                    } description: {
                        Text(stream.track?.displayTitle ?? "")
                    } actions: {
                        if stream.hasNext { Button("Next track") { stream.next() } }
                    }
                } else {
                    HStack(spacing: 80) {
                        ZStack {
                            let shown = reading ? lyrics : nil
                            // Stays in place under the lyrics, because it also loads the backdrop.
                            TrackArtwork(api: api, artwork: stream.track?.artwork, onImage: { backdrop = $0 })
                                .frame(width: 560, height: 560)
                                .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
                                .shadow(color: .black.opacity(0.55), radius: 40, y: 24)
                                .opacity(shown == nil ? 1 : 0)
                                .accessibilityHidden(true)
                            if let shown {
                                LyricsView(lyrics: shown, current: shown.current(at: stream.elapsed))
                                    .frame(width: 800).focusSection()
                            }
                        }
                        details
                    }
                    .padding(80)
                }
            }
            .environment(\.colorScheme, .dark)
            .task(id: stream.track?.id) { await loadLyrics() }
            .onPlayPauseCommand { if !stream.failed { stream.togglePlayback() } }
        }

        private func loadLyrics() async {
            lyrics = nil
            guard let id = stream.track?.id else { return }
            do {
                let found = try await api.lyrics(id)
                if !Task.isCancelled { lyrics = found }
            } catch MediaError.denied {
                if !Task.isCancelled { connection.denied(api) }
            } catch {
                // The music goes on without them.
            }
        }

        private var backdropView: some View {
            Color.black.overlay {
                if let backdrop {
                    Image(uiImage: backdrop)
                        .resizable()
                        .scaledToFill()
                        .blur(radius: 60)
                        .overlay(.black.opacity(0.68))
                } else {
                    LinearGradient(
                        colors: [Color(white: 0.12), .black], startPoint: .top, endPoint: .bottom
                    )
                }
            }
            .clipped()
            .accessibilityHidden(true)
        }

        private var details: some View {
            let track = stream.track
            return VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: 12) {
                    if let position = stream.position {
                        Text("Track \(position)").font(.headline).foregroundStyle(.secondary)
                    }
                    Text(track?.displayTitle ?? "")
                        .font(.system(size: 64, weight: .bold))
                        .lineLimit(2)
                        .minimumScaleFactor(0.7)
                    if let artists = track?.displayArtists, !artists.isEmpty {
                        Text(artists.joined(separator: ", "))
                            .font(.title2)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    if let album = track?.displayAlbum {
                        Text(album)
                            .font(.title3)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                progress
                controls
                if lyrics != nil {
                    Button {
                        reading.toggle()
                    } label: {
                        Label(reading ? "Hide lyrics" : "Lyrics", systemImage: "quote.bubble")
                    }
                    // Full width, so that Down from any control reaches it.
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .focusSection()
                }
            }
            .frame(maxWidth: 720, alignment: .leading)
        }

        private var progress: some View {
            VStack(alignment: .leading, spacing: 10) {
                if let duration = stream.duration {
                    GeometryReader { proxy in
                        Capsule().fill(.white.opacity(0.25))
                            .overlay(alignment: .leading) {
                                Capsule().fill(.white)
                                    .frame(width: proxy.size.width * (stream.elapsed / duration))
                            }
                    }
                    .frame(height: 8)
                    .accessibilityHidden(true)
                }
                let elapsed = PlaybackTime(stream.elapsed)
                let duration = stream.duration.map(PlaybackTime.init)
                Text(duration.map { "\(elapsed.clock) / \($0.clock)" } ?? elapsed.clock)
                    .font(.headline)
                    .monospacedDigit()
                    .accessibilityLabel("Playback progress")
                    .accessibilityValue(
                        duration.map { Text("\(elapsed.spoken()) of \($0.spoken())") } ?? Text(elapsed.spoken())
                    )
                    .foregroundStyle(.secondary)
            }
        }

        private var controls: some View {
            HStack(spacing: 28) {
                if stream.position != nil {
                    transport("Previous track", "backward.end.fill") { stream.previous() }
                }
                transport("Back 10 seconds", "gobackward.10") { stream.skip(seconds: -10) }
                    .disabled(stream.duration == nil)
                transport(playTitle, playIcon) { stream.togglePlayback() }
                    .focused($playFocused)
                transport("Forward 10 seconds", "goforward.10") { stream.skip(seconds: 10) }
                    .disabled(stream.duration == nil)
                if stream.position != nil {
                    transport("Next track", "forward.end.fill") { stream.next() }
                        .disabled(!stream.hasNext)
                }
            }
            .defaultFocus($playFocused, true)
            .onAppear { playFocused = true }
        }

        private func transport(
            _ label: String, _ icon: String, action: @escaping () -> Void
        ) -> some View {
            Button(action: action) {
                Image(systemName: icon)
                    .font(.title2)
                    .frame(width: 104, height: 88)
            }
            .buttonStyle(.card)
            .accessibilityLabel(label)
        }

        private var playTitle: String {
            stream.ended ? "Replay" : stream.isPlaying ? "Pause" : "Play"
        }

        private var playIcon: String {
            stream.ended ? "arrow.counterclockwise" : stream.isPlaying ? "pause.fill" : "play.fill"
        }
    }
#endif
