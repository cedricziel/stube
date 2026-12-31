#if os(tvOS)
    import SwiftUI
    import UIKit

    /// Full-screen audio player for one Music track: artwork, credits, progress and transport.
    struct NowPlaying: View {
        let api: Media
        let track: Entry
        @StateObject private var stream: Stream
        @State private var backdrop: UIImage?
        @Namespace private var transportFocus

        init(api: Media, track: Entry, connection: Connection) {
            self.api = api
            self.track = track
            _stream = StateObject(wrappedValue: Stream(api: api, route: .track(track.id), connection: connection))
        }

        var body: some View {
            ZStack {
                backdropView.ignoresSafeArea()
                if stream.failed {
                    ContentUnavailableView("Can’t play this track", systemImage: "play.slash")
                } else {
                    HStack(spacing: 80) {
                        TrackArtwork(api: api, artwork: track.artwork, onImage: { backdrop = $0 })
                            .frame(width: 560, height: 560)
                            .clipShape(RoundedRectangle(cornerRadius: 24, style: .continuous))
                            .shadow(color: .black.opacity(0.55), radius: 40, y: 24)
                            .accessibilityHidden(true)
                        details
                    }
                    .padding(80)
                }
            }
            .environment(\.colorScheme, .dark)
            .onAppear { stream.play() }
            .onDisappear { stream.stop() }
            .onPlayPauseCommand { if !stream.failed { stream.togglePlayback() } }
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
            VStack(alignment: .leading, spacing: 28) {
                VStack(alignment: .leading, spacing: 12) {
                    Text(track.displayTitle)
                        .font(.system(size: 64, weight: .bold))
                        .lineLimit(2)
                        .minimumScaleFactor(0.7)
                    if !track.displayArtists.isEmpty {
                        Text(track.displayArtists.joined(separator: ", "))
                            .font(.title2)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    if let album = track.displayAlbum {
                        Text(album)
                            .font(.title3)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                progress
                controls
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
                Text(timeLabel)
                    .font(.headline)
                    .monospacedDigit()
                    .accessibilityLabel("Playback progress")
                    .accessibilityValue(timeLabel)
                    .foregroundStyle(.secondary)
            }
        }

        private var controls: some View {
            HStack(spacing: 28) {
                transport("Back 10 seconds", "gobackward.10") { stream.skip(seconds: -10) }
                    .disabled(stream.duration == nil)
                transport(playTitle, playIcon) { stream.togglePlayback() }
                    .prefersDefaultFocus(true, in: transportFocus)
                transport("Forward 10 seconds", "goforward.10") { stream.skip(seconds: 10) }
                    .disabled(stream.duration == nil)
            }
            .focusScope(transportFocus)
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

        private var timeLabel: String {
            if let duration = stream.duration { return "\(time(stream.elapsed)) / \(time(duration))" }
            return time(stream.elapsed)
        }

        private var playTitle: String {
            stream.ended ? "Replay" : stream.isPlaying ? "Pause" : "Play"
        }

        private var playIcon: String {
            stream.ended ? "arrow.counterclockwise" : stream.isPlaying ? "pause.fill" : "play.fill"
        }

        private func time(_ seconds: Double) -> String {
            guard let total = Int(exactly: seconds.rounded(.down)) else { return "–:––" }
            return "\(total / 60):" + String(format: "%02d", total % 60)
        }
    }
#endif
