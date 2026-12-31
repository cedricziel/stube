#if os(tvOS)
    import SwiftUI
    import UIKit

    /// One Music list entry: authorized album artwork beside the track, artists and album.
    struct MusicTrackCard: View {
        let api: Media
        let track: Entry

        var body: some View {
            HStack(spacing: 24) {
                TrackArtwork(api: api, artwork: track.artwork)
                    .frame(width: 160, height: 160)
                    .clipShape(RoundedRectangle(cornerRadius: 12, style: .continuous))
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: 6) {
                    Text(track.displayTitle)
                        .font(.title3.weight(.semibold))
                        .lineLimit(1)
                    if !track.displayArtists.isEmpty {
                        Text(track.displayArtists.joined(separator: ", "))
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    if let album = track.displayAlbum {
                        Text(album)
                            .font(.callout)
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                }
                Spacer(minLength: 0)
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
        }
    }

    /// Authenticated Music artwork shared by the track card and Now Playing.
    struct TrackArtwork: View {
        @Environment(Connection.self) private var connection
        let api: Media
        let artwork: String?
        var onImage: (@MainActor (UIImage?) -> Void)?
        @State private var image: UIImage?
        @State private var failed = false

        var body: some View {
            Rectangle().fill(.quaternary)
                .overlay {
                    if let image {
                        Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                    } else if failed || artwork == nil {
                        GeometryReader { proxy in
                            Image(systemName: "music.note")
                                .font(
                                    .system(
                                        size: min(proxy.size.width, proxy.size.height) * 0.3,
                                        weight: .regular
                                    )
                                )
                                .foregroundStyle(.secondary)
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                        }
                    } else {
                        ProgressView()
                    }
                }
                .clipped()
                .task(id: artwork) { await load() }
        }

        private func load() async {
            image = nil
            failed = false
            onImage?(nil)
            guard let id = artwork else { return }
            do {
                let (data, _) = try await api.read(.artwork(id))
                try Task.checkCancellation()
                let loaded = UIImage(data: data)
                image = loaded
                failed = loaded == nil
                onImage?(loaded)
            } catch MediaError.denied {
                connection.denied(api)
            } catch {
                guard !Task.isCancelled else { return }
                image = nil
                failed = true
                onImage?(nil)
            }
        }
    }
#endif
