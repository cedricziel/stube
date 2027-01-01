import CoreGraphics
import Foundation
import ImageIO

struct HomeAlbum: Codable, Equatable {
    let id, title, file: String
}

/// The albums on the Apple TV home screen, as the app last saved them. The home
/// screen part of the app reads only this folder and holds no sign-in.
struct HomeAlbums {
    static let group = "group.dev.getstube.tv"
    private static let scheme = "stube-tv"
    private static let prefix = "stube:photos:album:"

    let folder: URL
    private var index: URL { folder.appending(path: "albums.json") }

    /// tvOS lets an app group write only to its caches.
    static var shared: HomeAlbums? {
        FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group)
            .map { HomeAlbums(folder: $0.appending(path: "Library/Caches/home")) }
    }

    var albums: [HomeAlbum] {
        guard let data = try? Data(contentsOf: index) else { return [] }
        return (try? JSONDecoder().decode([HomeAlbum].self, from: data)) ?? []
    }

    func picture(of album: HomeAlbum) -> URL { folder.appending(path: album.file) }

    /// Replaces the saved albums. The old pictures go last, so that the home screen
    /// always finds the ones it reads about.
    func show(_ next: [(id: String, title: String, picture: Data)]) throws {
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        let old = albums
        let new = try next.map { album in
            let saved = HomeAlbum(id: album.id, title: album.title, file: UUID().uuidString + ".jpg")
            try album.picture.write(to: picture(of: saved), options: .atomic)
            return saved
        }
        try JSONEncoder().encode(new).write(to: index, options: .atomic)
        for album in old { try? FileManager.default.removeItem(at: picture(of: album)) }
    }

    func clear() { try? FileManager.default.removeItem(at: folder) }

    static func link(to id: String) -> URL? {
        guard id.hasPrefix(prefix) else { return nil }
        return URL(string: "\(scheme)://album/\(id.dropFirst(prefix.count))")
    }

    /// Any app can send a link, so it opens only an album that is on the home screen.
    func album(for link: URL) -> HomeAlbum? {
        albums.first { Self.link(to: $0.id) == link }
    }

    /// `data` as a small 16:9 JPEG cut from the middle.
    static func wide(_ data: Data) -> Data? {
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true,
            kCGImageSourceThumbnailMaxPixelSize: 960,
        ]
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
            let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary)
        else { return nil }
        let width = min(image.width, image.height * 16 / 9)
        let height = min(image.height, width * 9 / 16)
        let middle = CGRect(
            x: (image.width - width) / 2, y: (image.height - height) / 2, width: width, height: height)
        let out = NSMutableData()
        guard let cut = image.cropping(to: middle),
            let target = CGImageDestinationCreateWithData(out, "public.jpeg" as CFString, 1, nil)
        else { return nil }
        CGImageDestinationAddImage(target, cut, [kCGImageDestinationLossyCompressionQuality: 0.8] as CFDictionary)
        return CGImageDestinationFinalize(target) ? out as Data : nil
    }
}
