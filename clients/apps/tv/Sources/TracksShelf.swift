#if os(tvOS)
    import SwiftUI

    /// Searchable Music track shelf. Typing stays local until the viewer submits.
    struct TracksShelf: View {
        let api: Media
        let connection: Connection
        @State private var browser = TrackBrowser()
        @State private var draft = ""
        @FocusState private var focus: Focus?

        private enum Focus: Hashable {
            case field
            case track(String)
        }

        var body: some View {
            VStack(alignment: .leading, spacing: 24) {
                searchBar
                content
            }
            .task(id: browser.request) { await load() }
        }

        private var searchBar: some View {
            VStack(alignment: .leading, spacing: 12) {
                HStack(spacing: 24) {
                    TextField("Search tracks by title", text: $draft)
                        .submitLabel(.search)
                        .textInputAutocapitalization(.never)
                        .autocorrectionDisabled()
                        .onSubmit { submit() }
                        .focused($focus, equals: .field)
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

        private var content: some View {
            ScrollView {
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
                    LazyVGrid(columns: [.init(.adaptive(minimum: 600))], spacing: 48) {
                        ForEach(browser.items) { entry in
                            NavigationLink {
                                NowPlaying(api: api, track: entry, connection: connection)
                            } label: {
                                MusicTrackCard(api: api, track: entry)
                            }
                            .focused($focus, equals: .track(entry.id))
                        }
                    }
                    .padding()
                    paging
                }
            }
        }

        @ViewBuilder private var paging: some View {
            if browser.failed || browser.cursor != nil {
                if browser.failed && !browser.loading { Text("Couldn’t load this page.") }
                Button(browser.loading ? "Loading…" : browser.failed ? "Try again" : "Load more") {
                    guard !browser.loading else { return }
                    if browser.failed {
                        browser.retry()
                    } else {
                        browser.loadMore()
                    }
                }
            } else if browser.loading {
                ProgressView()
            } else if browser.items.isEmpty {
                Text("No tracks")
            }
        }

        private func submit() {
            browser.search(draft)
            draft = browser.request.query.title ?? ""
        }

        private func clear() {
            draft = ""
            browser.search("")
            focus = .field
        }

        private func load() async {
            // Returning from Now Playing runs this again; a finished page stays as it is.
            guard browser.loading else { return }
            let request = browser.request
            do {
                let page = try await api.page(.tracks, cursor: request.cursor, search: request.query)
                try Task.checkCancellation()
                browser.receive(page, for: request)
                if let id = browser.focusTarget { focus = .track(id) }
            } catch MediaError.denied {
                if !Task.isCancelled { connection.denied(api) }
            } catch {
                if !Task.isCancelled { browser.fail(request) }
            }
        }
    }
#endif
