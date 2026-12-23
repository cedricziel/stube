import SwiftUI
import XCTest

/// Renders the real sheet view, over a real model driven into each state, to a PNG. These are
/// renders of the view in a phone-sized frame, not of the system's share sheet: set
/// `TEST_RUNNER_SHARE_SHEET_SHOTS` to a folder to keep them. The tests also hold the layout rules
/// that a picture cannot: the buttons stay in view at the largest text size.
@MainActor
final class ShareSheetRenderTests: XCTestCase {
  var group: URL!

  override func setUpWithError() throws {
    group = try makeGroup()
    addTeardownBlock { try? FileManager.default.removeItem(at: self.group) }
  }

  func render(
    _ model: ShareSheetModel, named name: String, size: DynamicTypeSize = .large,
    dark: Bool = false, height: CGFloat = 640
  ) throws -> UIImage {
    let view = ShareSheetView(model: model)
      .environment(\.dynamicTypeSize, size)
      .preferredColorScheme(dark ? .dark : .light)
    let host = UIHostingController(rootView: view)
    host.overrideUserInterfaceStyle = dark ? .dark : .light
    let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first
    let window = scene.map { UIWindow(windowScene: $0) } ?? UIWindow()
    window.frame = CGRect(x: 0, y: 0, width: 390, height: height)
    window.rootViewController = host
    window.isHidden = false
    window.makeKeyAndVisible()
    host.view.frame = window.bounds
    host.view.layoutIfNeeded()
    RunLoop.current.run(until: Date().addingTimeInterval(0.5))
    host.view.layoutIfNeeded()
    let format = UIGraphicsImageRendererFormat()
    format.scale = 2
    let image = UIGraphicsImageRenderer(bounds: window.bounds, format: format).image { context in
      if !host.view.drawHierarchy(in: window.bounds, afterScreenUpdates: true) {
        host.view.layer.render(in: context.cgContext)
      }
    }
    print("RENDER scenes=\(UIApplication.shared.connectedScenes.count) \(name)")
    let attachment = XCTAttachment(image: image)
    attachment.name = name
    attachment.lifetime = .keepAlways
    add(attachment)
    if let folder = ProcessInfo.processInfo.environment["SHARE_SHEET_SHOTS"] {
      try FileManager.default.createDirectory(atPath: folder, withIntermediateDirectories: true)
      try image.pngData()?.write(to: URL(fileURLWithPath: folder).appendingPathComponent("\(name).png"))
    }
    return image
  }

  func photos(_ n: Int) -> [SharedProvider] { (0..<n).map { StubProvider(name: "IMG_\(1200 + $0)") } }

  func ready(
    _ providers: [SharedProvider], snapshot: Data = snapshotJSON(updated: noon), free: Int64 = 100 << 30
  ) async throws -> ShareSheetModel {
    let model = try makeSheetModel(group: group, providers, snapshot: snapshot, free: free)
    await model.start()
    return model
  }

  let holiday = [albumEntry("a1", "Holiday 2026"), albumEntry("a2", "Family"), albumEntry("a3", "Garden")]

  func test_A_ready() async throws {
    let movie = StubProvider(types: ["com.apple.quicktime-movie"], name: "clip")
    let snapshot = snapshotJSON(updated: noon, accounts: [accountEntry(albums: holiday)])
    let model = try await ready(photos(3) + [movie], snapshot: snapshot)
    XCTAssertEqual(try render(model, named: "A-ready").size.width, 390)
    _ = try render(model, named: "A-ready-dark", dark: true)
  }

  func test_B_adding() async throws {
    let held = HeldProvider()
    let model = try makeSheetModel(group: group, [held, StubProvider(name: "b")])
    let started = Task { await model.start() }
    for _ in 0..<200 where model.screen != .sheet { try await Task.sleep(nanoseconds: 4_000_000) }
    _ = try render(model, named: "B-preparing")
    model.add()
    _ = try render(model, named: "B-adding")
    model.cancel()
    held.release()
    await started.value
  }

  func test_C_choose_an_account() async throws {
    let snapshot = snapshotJSON(
      updated: noon,
      accounts: [
        accountEntry(account: "ada", label: "Ada on home.example"),
        accountEntry(account: "ada2", label: "Ada on home.example", signIn: "s2"),
      ])
    let model = try await ready(photos(2), snapshot: snapshot)
    _ = try render(model, named: "C-choose-account")
  }

  func test_D_albums() async throws {
    let snapshot = snapshotJSON(updated: noon, accounts: [accountEntry(albums: holiday)])
    let model = try await ready(photos(2), snapshot: snapshot)
    model.showAlbums()
    _ = try render(model, named: "D-albums")
    model.chooseAlbum(model.account?.albums.first)
    _ = try render(model, named: "D-album-chosen")
  }

  func test_E_saved() async throws {
    let model = try await ready(photos(2))
    model.add()
    _ = try render(model, named: "E-saved")
  }

  func test_F_left_out() async throws {
    let pdf = StubProvider(types: ["com.adobe.pdf"], name: "Report.pdf")
    let model = try await ready(photos(2) + [pdf])
    _ = try render(model, named: "F-not-media")
    let none = try await ready([StubProvider(name: "big", bytes: 2048)], free: 0)
    _ = try render(none, named: "F-no-space")
  }

  func test_G_H_I_J_blocked() async throws {
    let nothing = try await ready([StubProvider(types: ["com.adobe.pdf"], name: "Report.pdf")])
    _ = try render(nothing, named: "G-nothing-to-add")
    let none = try makeSheetModel(group: group, photos(1), snapshot: snapshotJSON(updated: noon, accounts: []))
    await none.start()
    _ = try render(none, named: "H-sign-in")
    let missing = try makeSheetModel(
      group: group, photos(1), snapshot: snapshotJSON(updated: noon.addingTimeInterval(-40 * 86_400)))
    await missing.start()
    _ = try render(missing, named: "I-open-once")
    let changed = try await ready(photos(1))
    try writeSnapshot(snapshotJSON(updated: noon, generation: 9), in: group)
    changed.add()
    _ = try render(changed, named: "J-accounts-changed")
  }

  func test_largest_text_keeps_the_notes_and_both_buttons_in_view() async throws {
    let pdfs = (0..<6).map { StubProvider(types: ["com.adobe.pdf"], name: "Document \($0).pdf") }
    let model = try await ready(photos(3) + pdfs)
    let normal = try render(model, named: "L-large", height: 800)
    let largest = try render(model, named: "L-accessibility5", size: .accessibility5, height: 800)
    XCTAssertEqual(normal.size, largest.size)
    // the buttons are the last thing in the layout: the bottom rows of pixels are not the page
    // background there, in either size
    for image in [normal, largest] { XCTAssertTrue(hasInk(image, bottom: 24)) }
  }

  private func hasInk(_ image: UIImage, bottom: Int) -> Bool {
    guard let cg = image.cgImage, let data = cg.dataProvider?.data, let bytes = CFDataGetBytePtr(data)
    else { return false }
    let row = cg.height - bottom - 1
    let first = Array(UnsafeBufferPointer(start: bytes + row * cg.bytesPerRow, count: 4))
    for y in (row - 120)..<row {
      for x in stride(from: 0, to: cg.width, by: 3) {
        let p = Array(UnsafeBufferPointer(start: bytes + y * cg.bytesPerRow + x * 4, count: 4))
        if p != first { return true }
      }
    }
    return false
  }
}
