import CoreGraphics
import Foundation
import ImageIO
import Testing

@testable import TVMedia

private let id = "stube:photos:album:01900000-0000-7000-8000-000000000001"
private let other = "stube:photos:album:01900000-0000-7000-8000-000000000002"

private func folder() -> URL {
    FileManager.default.temporaryDirectory.appending(path: "home-\(UUID().uuidString)")
}

private func picture(_ width: Int, _ height: Int) -> Data {
    let context = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8, bytesPerRow: 0,
        space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue)!
    let data = NSMutableData()
    let target = CGImageDestinationCreateWithData(data, "public.png" as CFString, 1, nil)!
    CGImageDestinationAddImage(target, context.makeImage()!, nil)
    CGImageDestinationFinalize(target)
    return data as Data
}

@Test func homeAlbumsKeepOnlyTheLastSet() throws {
    let home = HomeAlbums(folder: folder())
    defer { home.clear() }
    #expect(home.albums.isEmpty)
    try home.show([(id, "Summer", Data("a".utf8)), (other, "Winter", Data("b".utf8))])
    #expect(home.albums.map(\.title) == ["Summer", "Winter"])
    #expect(try Data(contentsOf: home.picture(of: home.albums[1])) == Data("b".utf8))
    try home.show([(id, "Summer 2026", Data("c".utf8))])
    #expect(home.albums.map(\.title) == ["Summer 2026"])
    #expect(try FileManager.default.contentsOfDirectory(atPath: home.folder.path).count == 2)
    home.clear()
    #expect(home.albums.isEmpty && !FileManager.default.fileExists(atPath: home.folder.path))
}

@Test func homeLinksOpenOnlyAlbumsThatAreShown() throws {
    let home = HomeAlbums(folder: folder())
    defer { home.clear() }
    try home.show([(id, "Summer", Data("a".utf8))])
    let link = try #require(HomeAlbums.link(to: id))
    #expect(home.album(for: link)?.title == "Summer")
    for wrong in [
        "stube-tv://album/01900000-0000-7000-8000-000000000002", "stube-tv://album/", "stube-tv://album/../x",
        "https://album/01900000-0000-7000-8000-000000000001",
        "stube-tv://track/01900000-0000-7000-8000-000000000001",
    ] {
        #expect(home.album(for: try #require(URL(string: wrong))) == nil, "\(wrong)")
    }
}

@Test func homePicturesAreSmallAndWide() throws {
    for (width, height) in [(2400, 1600), (1000, 3000), (320, 180)] {
        let data = try #require(HomeAlbums.wide(picture(width, height)))
        let image = try #require(CGImageSourceCreateWithData(data as CFData, nil))
        let read = try #require(CGImageSourceCreateImageAtIndex(image, 0, nil))
        #expect(abs(Double(read.width) / Double(read.height) - 16.0 / 9) < 0.02)
        #expect(read.width <= 960)
    }
    #expect(HomeAlbums.wide(Data("no picture".utf8)) == nil)
}

@MainActor private final class Source {
    var albums = [Entry(id: id, title: "Summer", cover: "one"), Entry(id: other, title: "No cover")]
    var error: Error?
    var before: (() -> Void)?
    var reads = 0
    func list() async throws -> [Entry] {
        reads += 1
        before?()
        if let error { throw error }
        return albums
    }
}

@MainActor private func setting() -> (HomeSetting, HomeAlbums, UserDefaults) {
    let name = "home-\(UUID().uuidString)"
    let defaults = UserDefaults(suiteName: name)!
    let home = HomeAlbums(folder: folder())
    return (HomeSetting(home: home, defaults: defaults, changed: {}), home, defaults)
}

@MainActor @Test func homeStaysEmptyUntilTurnedOn() async throws {
    let (setting, home, defaults) = setting()
    defer { home.clear() }
    let source = Source()
    #expect(!setting.on)
    try await setting.refresh(albums: source.list) { _ in picture(640, 360) }
    #expect(source.reads == 0 && home.albums.isEmpty)

    setting.turn(on: true)
    try await setting.refresh(albums: source.list) { _ in picture(640, 360) }
    #expect(home.albums.map(\.title) == ["Summer"])
    #expect(HomeSetting(home: home, defaults: defaults, changed: {}).on)

    setting.turn(on: false)
    #expect(home.albums.isEmpty && !HomeSetting(home: home, defaults: defaults, changed: {}).on)
}

@MainActor @Test func homeKeepsItsAlbumsWhenTheServerIsAway() async throws {
    let (setting, home, _) = setting()
    defer { home.clear() }
    let source = Source()
    setting.turn(on: true)
    try await setting.refresh(albums: source.list) { _ in picture(640, 360) }
    source.error = URLError(.notConnectedToInternet)
    await #expect(throws: URLError.self) {
        try await setting.refresh(albums: source.list) { _ in picture(640, 360) }
    }
    #expect(home.albums.count == 1)
}

@MainActor @Test func lateAlbumsNeverReturnAfterTurningOff() async throws {
    let (setting, home, _) = setting()
    defer { home.clear() }
    let source = Source()
    setting.turn(on: true)
    source.before = { setting.turn(on: false) }
    try await setting.refresh(albums: source.list) { _ in picture(640, 360) }
    #expect(home.albums.isEmpty)
    source.before = {
        setting.turn(on: false)
        setting.turn(on: true)
    }
    setting.turn(on: true)
    try await setting.refresh(albums: source.list) { _ in picture(640, 360) }
    #expect(home.albums.isEmpty)
}
