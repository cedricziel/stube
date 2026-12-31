#if os(tvOS)
    import SwiftUI

    struct FeaturedAlbum: View {
        let api: Media
        let album: Entry

        var body: some View {
            GeometryReader { proxy in
                ZStack(alignment: .topLeading) {
                    background
                    gradients(in: proxy.size)
                    VStack(alignment: .leading, spacing: 14) {
                        Text(album.title ?? String(localized: "Untitled"))
                            .font(.system(size: 88, weight: .bold, design: .rounded))
                            .foregroundStyle(.white)
                            .lineLimit(2)
                            .minimumScaleFactor(0.6)
                            .shadow(color: .black.opacity(0.45), radius: 18, y: 6)
                            .accessibilityAddTraits(.isHeader)
                        if let count = album.count {
                            Text("^[\(count) item](inflect: true)")
                                .font(.title2.weight(.semibold))
                                .foregroundStyle(.white.opacity(0.88))
                                .shadow(color: .black.opacity(0.4), radius: 8, y: 3)
                        }
                    }
                    .padding(.leading, 96)
                    .padding(.trailing, proxy.size.width * 0.35)
                    .padding(.top, proxy.size.height * 0.31)
                    .frame(width: proxy.size.width, alignment: .leading)
                    .accessibilityElement(children: .combine)
                }
                .frame(width: proxy.size.width, height: proxy.size.height)
            }
            .background(Color.black)
            .clipped()
        }

        @ViewBuilder private var background: some View {
            if let cover = album.cover {
                Picture(api: api, asset: cover, full: true, fill: true)
                    .id(cover)
            } else {
                fallback
            }
        }

        private var fallback: some View {
            ZStack {
                LinearGradient(
                    colors: [Color.indigo.opacity(0.65), Color.black],
                    startPoint: .topLeading, endPoint: .bottomTrailing
                )
                Image(systemName: "photo.on.rectangle.angled")
                    .font(.system(size: 200, weight: .ultraLight))
                    .foregroundStyle(.secondary.opacity(0.55))
            }
            .accessibilityHidden(true)
        }

        private func gradients(in size: CGSize) -> some View {
            ZStack {
                LinearGradient(
                    stops: [
                        .init(color: .black.opacity(0.9), location: 0),
                        .init(color: .black.opacity(0.55), location: 0.35),
                        .init(color: .black.opacity(0), location: 0.75),
                    ],
                    startPoint: .leading, endPoint: .trailing
                )
                .frame(width: size.width * 0.8)
                .frame(maxWidth: .infinity, alignment: .leading)
                LinearGradient(
                    stops: [
                        .init(color: .black.opacity(0), location: 0.35),
                        .init(color: .black.opacity(0.55), location: 0.72),
                        .init(color: .black.opacity(0.9), location: 1),
                    ],
                    startPoint: .top, endPoint: .bottom
                )
                .frame(height: size.height)
            }
            .allowsHitTesting(false)
            .accessibilityHidden(true)
        }
    }
#endif
