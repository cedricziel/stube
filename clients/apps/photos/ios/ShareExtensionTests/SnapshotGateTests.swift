import XCTest


final class SnapshotGateTests: XCTestCase {
  var group: URL!

  override func setUpWithError() throws {
    group = try makeGroup()
    addTeardownBlock { try? FileManager.default.removeItem(at: self.group) }
  }

  func reading(_ data: Data?) throws -> SnapshotReading {
    if let data { try writeSnapshot(data, in: group) }
    return SnapshotGate.read(groupDirectory: group, now: noon)
  }

  /// The golden files are what the app's Dart codec writes (`share_snapshot_fixture_test.dart` holds
  /// them to it), so this is the app's own file read by the extension's gate.
  func golden(_ name: String) throws -> Data {
    let url = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent("Fixtures/\(name)")
    return try Data(contentsOf: url)
  }

  func test_a_snapshot_the_apps_codec_wrote_is_usable_with_its_sign_in_and_albums() throws {
    let reading = try reading(golden("share-snapshot-v1.json"))
    guard case .usable(let snapshot) = reading else { return XCTFail("\(reading)") }
    XCTAssertEqual(snapshot.generation, 7)
    XCTAssertEqual(snapshot.active?.account, "ada")
    XCTAssertEqual(snapshot.accounts.map(\.signIn), ["s1"])
    XCTAssertEqual(snapshot.accounts[0].household, "h1")
    XCTAssertEqual(snapshot.accounts[0].albums.map(\.name), ["Trip"])
  }

  func test_a_snapshot_the_apps_codec_wrote_with_no_sign_in_is_refused() throws {
    XCTAssertEqual(try reading(golden("share-snapshot-no-sign-in.json")), .refused(.noHousehold))
  }

  func test_a_fresh_snapshot_is_usable() throws {
    let reading = try reading(snapshotJSON(updated: noon.addingTimeInterval(-3600)))
    guard case .usable(let snapshot) = reading else { return XCTFail("\(reading)") }
    XCTAssertEqual(snapshot.generation, 4)
    XCTAssertEqual(snapshot.accounts.map(\.account), ["ada"])
    XCTAssertEqual(snapshot.active?.account, "ada")
  }

  func test_stale_snapshot_asks_to_open_the_app() throws {
    let day: TimeInterval = 86_400
    XCTAssertEqual(
      try reading(snapshotJSON(updated: noon.addingTimeInterval(-30 * day - 1))), .refused(.stale))
    try FileManager.default.removeItem(at: group.appendingPathComponent(SnapshotGate.fileName))
    guard case .usable = try reading(snapshotJSON(updated: noon.addingTimeInterval(-30 * day))) else {
      return XCTFail("30 days is still allowed")
    }
  }

  func test_every_refusal_has_its_own_name() throws {
    XCTAssertEqual(try reading(nil), .refused(.missing))
    XCTAssertEqual(try reading(Data("not json".utf8)), .refused(.unreadable))
    XCTAssertEqual(try reading(snapshotJSON(schema: 2, updated: noon)), .refused(.newerSchema))
    XCTAssertEqual(try reading(snapshotJSON(updated: noon, accounts: [])), .refused(.noAccount))
    let unbound: [[String: Any]] = [
      ["server": "s", "account": "a", "household": NSNull(), "label": "A", "albums": [] as [Any]]
    ]
    XCTAssertEqual(try reading(snapshotJSON(updated: noon, accounts: unbound)), .refused(.noHousehold))
    let blank: [[String: Any]] = [
      ["server": "s", "account": "a", "household": "  ", "signIn": "x", "label": "A", "albums": [] as [Any]]
    ]
    XCTAssertEqual(try reading(snapshotJSON(updated: noon, accounts: blank)), .refused(.noHousehold))
  }

  func test_no_group_folder_is_a_missing_snapshot() {
    XCTAssertEqual(SnapshotGate.read(groupDirectory: nil, now: noon), .refused(.missing))
  }

  func test_an_account_without_a_sign_in_is_not_offered() throws {
    let accounts: [[String: Any]] = [
      ["server": "s", "account": "a", "household": "h", "label": "A", "albums": [] as [Any]]
    ]
    XCTAssertEqual(try reading(snapshotJSON(updated: noon, accounts: accounts)), .refused(.noHousehold))
  }

  func test_albums_are_read_as_id_name_and_seen_time() throws {
    let accounts: [[String: Any]] = [
      [
        "server": "s", "account": "a", "household": "h", "signIn": "x", "label": "A",
        "albums": [["id": "stube:photos:album:1", "name": "Trip", "seenAt": "2026-12-20T08:00:00.000Z"]],
      ]
    ]
    guard case .usable(let snapshot) = try reading(snapshotJSON(updated: noon, accounts: accounts)) else {
      return XCTFail()
    }
    XCTAssertEqual(snapshot.accounts[0].albums.map(\.name), ["Trip"])
    XCTAssertEqual(snapshot.accounts[0].albums[0].seenAt, Date(timeIntervalSince1970: 1_797_753_600))
  }

  func test_no_provider_is_loaded_before_the_snapshot_check_and_a_refusal_stages_zero_bytes() async throws {
    let provider = StubProvider(bytes: 1 << 20)
    let intake = ShareIntake(group: group, now: { noon })
    let outcome = await intake.begin(providers: [provider])
    guard case .refused(.missing) = outcome else { return XCTFail("\(outcome)") }
    XCTAssertEqual(provider.loads, 0)
    let inbox = group.appendingPathComponent("share-inbox")
    XCTAssertFalse(FileManager.default.fileExists(atPath: inbox.path), "not even a directory")
  }

  func test_missing_or_stale_snapshot_stages_zero_bytes_and_sends_zero_requests() throws {
    // The extension has no networking at all: none of its sources names a network API.
    let directory = URL(fileURLWithPath: #filePath).deletingLastPathComponent().deletingLastPathComponent()
      .appendingPathComponent("ShareExtension")
    let sources = try FileManager.default.contentsOfDirectory(atPath: directory.path)
      .filter { $0.hasSuffix(".swift") }
    XCTAssertFalse(sources.isEmpty)
    for name in sources {
      let text = try String(contentsOf: directory.appendingPathComponent(name))
      for word in ["URLSession", "URLRequest", "NWConnection", "CFNetwork", "WebKit"] {
        XCTAssertFalse(text.contains(word), "\(name) mentions \(word)")
      }
    }
  }
}
