#if os(tvOS)
    import SwiftUI

    /// The Photos tab: albums, or the whole library by month.
    struct PhotoShelf: View {
        private enum Part: String, CaseIterable {
            case albums = "Albums"
            case all = "All photos"
        }

        let api: Media
        let connection: Connection
        @State private var part = Part.albums

        var body: some View {
            Group {
                switch part {
                case .albums: Shelf(api: api, listing: .albums)
                case .all: PhotoMonths(api: api, connection: connection)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .safeAreaInset(edge: .top) { PartPicker(part: $part) }
        }
    }

    /// The months that hold photos, beside the photos of the selected one.
    struct PhotoMonths: View {
        let api: Media
        let connection: Connection
        @State private var selected: String?

        var body: some View {
            Fetched(api: api, connection: connection, failure: "Couldn’t load your photos.") {
                try await api.page(.months).items
            } content: { months in
                if let first = months.first {
                    let shown = selected ?? first.id
                    HStack(alignment: .top, spacing: 24) {
                        ScrollView {
                            LazyVStack(spacing: 16) {
                                ForEach(months) { month($0, selected: $0.id == shown) }
                            }
                            .padding(24)
                        }
                        .frame(width: 510)
                        .focusSection()
                        Shelf(api: api, listing: .month(shown)).id(shown).focusSection()
                    }
                } else {
                    Text("No photos yet")
                }
            }
        }

        private func month(_ month: Entry, selected: Bool) -> some View {
            Button {
                self.selected = month.id
            } label: {
                HStack(spacing: 12) {
                    Image(systemName: "checkmark").imageScale(.small).opacity(selected ? 1 : 0)
                        .accessibilityHidden(true)
                    Text(month.displayTitle).lineLimit(1).minimumScaleFactor(0.8)
                    Spacer(minLength: 0)
                    Text(month.count ?? 0, format: .number).foregroundStyle(.secondary)
                }
            }
            .accessibilityAddTraits(selected ? .isSelected : [])
        }
    }
#endif
