#if os(tvOS)
    import SwiftUI

    /// Searchable Music track shelf. Typing stays local until the viewer submits.
    struct TracksShelf: View {
        let api: Media
        let connection: Connection
        @State private var browser = TrackBrowser()
        @State private var draft = ""
        @FocusState private var typing: Bool

        var body: some View {
            VStack(alignment: .leading, spacing: 24) {
                searchBar
                content
            }
        }

        private var searchBar: some View {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 24) {
                    TextField("Search tracks by title", text: $draft)
                        .submitLabel(.search)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .onSubmit { submit() }
                        .focused($typing)
                    Button("Search") { submit() }
                    if !draft.isEmpty || browser.request.query != .all {
                        Button("Clear") { clear() }
                    }
                }
                if let title = browser.request.query.title {
                    Text("Tracks matching “\(title)”")
                        .font(.callout)
                        .foregroundStyle(.secondary)
                }
            }
            .padding(.horizontal)
            .padding(.top)
        }

        @ViewBuilder private var content: some View {
            if let title = browser.request.query.title, !browser.loading, !browser.failed,
                browser.cursor == nil, browser.items.isEmpty
            {
                ContentUnavailableView {
                    Label("No matching tracks", systemImage: "magnifyingglass")
                } description: {
                    Text("No tracks match “\(title)”. Try another title or clear the search.")
                }
                .frame(maxWidth: .infinity)
            } else {
                MusicPages(
                    api: api, connection: connection, listing: .tracks, minimum: 600, empty: "No tracks",
                    browser: $browser
                ) { entry in
                    NavigationLink {
                        NowPlaying(api: api, connection: connection, queue: TrackQueue(tracks: [entry]))
                    } label: {
                        MusicTrackCard(api: api, track: entry)
                    }
                }
            }
        }

        private func submit() {
            browser.search(draft)
            draft = browser.request.query.title ?? ""
        }

        private func clear() {
            draft = ""
            browser.search("")
            typing = true
        }
    }
#endif
