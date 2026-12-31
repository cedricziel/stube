#if os(tvOS)
    import SwiftUI
    import UIKit

    /// One Music list entry: authorized album artwork beside the track, artists and album.
    struct MusicTrackCard: View {
        @Environment(Connection.self) private var connection
        let api: Media
        let track: Entry
        @State private var image: UIImage?
        @State private var failed = false

        var body: some View {
            HStack(spacing: 24) {
                artwork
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
            .task(id: track.artwork) { await loadArtwork() }
            .accessibilityElement(children: .combine)
        }

        private var artwork: some View {
            Rectangle().fill(.quaternary)
                .overlay {
                    if let image {
                        Image(uiImage: image).resizable().aspectRatio(contentMode: .fill)
                    } else if failed || track.artwork == nil {
                        Image(systemName: "music.note")
                            .font(.system(size: 48, weight: .regular))
                            .foregroundStyle(.secondary)
                    } else {
                        ProgressView()
                    }
                }
                .clipped()
        }

        private func loadArtwork() async {
            guard let id = track.artwork else {
                image = nil
                failed = false
                return
            }
            do {
                let (data, _) = try await api.read(.artwork(id))
                try Task.checkCancellation()
                image = UIImage(data: data)
                failed = image == nil
            } catch MediaError.denied {
                connection.denied(api)
            } catch {
                if !Task.isCancelled {
                    image = nil
                    failed = true
                }
            }
        }
    }
#endif
