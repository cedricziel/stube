@preconcurrency import TVServices

/// Shows the albums that the app saved, when Stube is in the top row.
final class ContentProvider: TVTopShelfContentProvider {
    override func loadTopShelfContent() async -> (any TVTopShelfContent)? {
        guard let home = HomeAlbums.shared else { return nil }
        let items = home.albums.map { album in
            let item = TVTopShelfSectionedItem(identifier: album.id)
            item.title = album.title
            item.imageShape = .hdtv
            item.setImageURL(home.picture(of: album), for: .screenScale2x)
            item.displayAction = HomeAlbums.link(to: album.id).map { TVTopShelfAction(url: $0) }
            return item
        }
        guard !items.isEmpty else { return nil }
        let section = TVTopShelfItemCollection(items: items)
        section.title = "Albums"
        return TVTopShelfSectionedContent(sections: [section])
    }
}
