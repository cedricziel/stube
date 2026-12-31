import Testing

@testable import TVMedia

private func page(_ ids: String..., next: String? = nil) -> Page {
    Page(items: ids.map { Entry(id: $0) }, nextCursor: next)
}

@Test func musicTitleSearchResetsAndLoadsFirstPageOnSubmitAndClear() {
    var browser = TrackBrowser()
    browser.receive(page("all", next: "old"), for: browser.request)
    browser.search("  blue  ")
    #expect(browser.request.query.title == "blue")
    #expect(browser.items.isEmpty && browser.request.cursor == nil && browser.loading)
    browser.receive(page("one", next: "more"), for: browser.request)
    #expect(browser.focusTarget == nil)
    browser.loadMore()
    #expect(browser.request.cursor == "more" && browser.request.query.title == "blue")
    browser.receive(page("one", "two", "three"), for: browser.request)
    #expect(browser.items.map(\.id) == ["one", "two", "three"])
    #expect(browser.focusTarget == "two")
    browser.search("")
    #expect(browser.request.query == .all && browser.request.cursor == nil)
    #expect(browser.focusTarget == nil && browser.items.isEmpty)
}

@Test func musicTitleSearchRetainsQueryForRetryAndCursorForPagingRetry() {
    var browser = TrackBrowser()
    browser.search("night")
    browser.fail(browser.request)
    #expect(browser.failed && browser.items.isEmpty)
    browser.retry()
    #expect(browser.request.query.title == "night" && browser.request.cursor == nil)
    browser.receive(page("one", next: "next"), for: browser.request)
    browser.loadMore()
    let failed = browser.request
    browser.fail(failed)
    #expect(browser.items.map(\.id) == ["one"] && browser.failed)
    browser.retry()
    #expect(browser.request.query == failed.query && browser.request.cursor == "next")
    #expect(!browser.failed && browser.loading && browser.request != failed)
}

@Test func musicTitleSearchIgnoresStaleResults() {
    var browser = TrackBrowser()
    browser.search("same")
    let old = browser.request
    browser.search("other")
    browser.search("same")
    browser.receive(page("current"), for: browser.request)
    browser.receive(page("late", next: "stale"), for: old)
    browser.fail(old)
    #expect(browser.items.map(\.id) == ["current"])
    #expect(!browser.failed && !browser.loading && browser.cursor == nil)
}
