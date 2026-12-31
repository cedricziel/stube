#if os(tvOS)
    import SwiftUI

    /// The paged grid behind every Music list. It loads `browser.request` and moves focus to newly loaded items.
    struct MusicPages<Item: View>: View {
        let api: Media
        let connection: Connection
        let listing: Listing
        let minimum: CGFloat
        let empty: String
        @Binding var browser: TrackBrowser
        @ViewBuilder let item: (Entry) -> Item
        @FocusState private var focused: String?

        var body: some View {
            ScrollView {
                LazyVGrid(columns: [.init(.adaptive(minimum: minimum), spacing: 48)], spacing: 48) {
                    ForEach(browser.items) { entry in
                        item(entry).focused($focused, equals: entry.id)
                    }
                }
                .padding()
                .padding(.top, 24)
                paging
            }
            // Down from the switch must also reach a lone item at the far left.
            .focusSection()
            .task(id: browser.request) { await load() }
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
                Text(empty)
            }
        }

        private func load() async {
            // Returning from another screen runs this again; a finished page stays as it is.
            guard browser.loading else { return }
            let request = browser.request
            do {
                let page = try await api.page(listing, cursor: request.cursor, search: request.query)
                try Task.checkCancellation()
                browser.receive(page, for: request)
                if let id = browser.focusTarget { focused = id }
            } catch MediaError.denied {
                if !Task.isCancelled { connection.denied(api) }
            } catch {
                if !Task.isCancelled { browser.fail(request) }
            }
        }
    }
#endif
