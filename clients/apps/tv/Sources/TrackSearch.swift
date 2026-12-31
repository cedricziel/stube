import Foundation

/// A submitted Music title search: trimmed locally and otherwise sent unchanged for server normalization.
struct TrackTitleSearch: Equatable, Sendable {
    let title: String?

    init(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        title = trimmed.isEmpty ? nil : trimmed
    }

    static let all = TrackTitleSearch("")
}

/// One page load. The number tells a repeated search or retry apart from the load it replaced.
struct TrackRequest: Equatable, Sendable {
    fileprivate(set) var number = 0
    fileprivate(set) var query: TrackTitleSearch = .all
    fileprivate(set) var cursor: String?
}

/// Search, paging and retry state for the Music shelf, which loads `request` while `loading` is true.
struct TrackBrowser {
    private(set) var request = TrackRequest()
    private(set) var items: [Entry] = []
    private(set) var cursor: String?
    private(set) var loading = true
    private(set) var failed = false
    /// The first track added by the last Load more.
    private(set) var focusTarget: String?

    mutating func search(_ text: String) {
        items = []
        cursor = nil
        load(TrackTitleSearch(text), cursor: nil)
    }

    mutating func loadMore() {
        guard !loading, let cursor else { return }
        load(request.query, cursor: cursor)
    }

    mutating func retry() {
        guard failed else { return }
        load(request.query, cursor: request.cursor)
    }

    mutating func receive(_ page: Page, for answered: TrackRequest) {
        guard loading, answered == request else { return }
        var seen = Set(items.map(\.id))
        let additions = page.items.filter { seen.insert($0.id).inserted }
        items += additions
        if answered.cursor != nil { focusTarget = additions.first?.id }
        cursor = page.nextCursor
        loading = false
    }

    mutating func fail(_ answered: TrackRequest) {
        guard loading, answered == request else { return }
        failed = true
        loading = false
    }

    private mutating func load(_ query: TrackTitleSearch, cursor: String?) {
        request = TrackRequest(number: request.number + 1, query: query, cursor: cursor)
        focusTarget = nil
        failed = false
        loading = true
    }
}
