import UIKit
import XCTest

/// A provider that holds its file back until the test lets it go, so a test can act while the copy
/// is running.
final class HeldProvider: SharedProvider {
  let inner: StubProvider
  private let lock = NSLock()
  private var open = false
  var typeIdentifiers: [String] { inner.typeIdentifiers }
  var suggestedName: String? { inner.suggestedName }

  init(name: String = "held", bytes: Int = 4096) { inner = StubProvider(name: name, bytes: bytes) }

  func release() {
    lock.lock()
    open = true
    lock.unlock()
  }

  private var isOpen: Bool {
    lock.lock()
    defer { lock.unlock() }
    return open
  }

  func withFile(of typeIdentifier: String, _ body: @escaping (URL) throws -> Void) async throws {
    while !isOpen { try await Task.sleep(nanoseconds: 2_000_000) }
    try await inner.withFile(of: typeIdentifier, body)
  }
}

func accountEntry(
  server: String = "https://home.example", account: String = "ada", label: String = "Ada on home.example",
  signIn: String = "s1", albums: [[String: Any]] = []
) -> [String: Any] {
  [
    "server": server, "account": account, "household": "h1", "signIn": signIn, "label": label,
    "albums": albums,
  ]
}

func albumEntry(_ id: String, _ name: String) -> [String: Any] {
  ["id": id, "name": name, "seenAt": ISO8601DateFormatter().string(from: noon)]
}

/// A model over a real stager and intake in [group], with the clock stopped at noon and no waiting.
@MainActor
func makeSheetModel(
  group: URL, _ providers: [SharedProvider], snapshot: Data? = snapshotJSON(updated: noon),
  voiceOver: Bool = false, free: Int64 = 100 << 30, finish: @escaping (Bool) -> Void = { _ in },
  announce: @escaping (String) -> Void = { _ in }, now: @escaping () -> Date = { noon },
  leaseSleep: @escaping (TimeInterval) async -> Void = ShareStager.systemSleep,
  preferred: [String] = ["en-US"]
) throws -> ShareSheetModel {
  if let snapshot { try writeSnapshot(snapshot, in: group) }
  var stager = ShareStager(group: group)
  stager.now = now
  stager.freeSpace = { _ in free }
  var intake = ShareIntake(group: group)
  intake.now = now
  return ShareSheetModel(
    intake: intake, stager: stager, providers: providers, finish: finish,
    voiceOverRunning: { voiceOver }, announce: announce, closeAfter: 0, sleep: { _ in },
    leaseSleep: leaseSleep, preferred: preferred)
}

@MainActor
final class ShareSheetModelTests: XCTestCase {
  var group: URL!
  var finished: [Bool] = []
  var announced: [String] = []

  override func setUpWithError() throws {
    group = try makeGroup()
    addTeardownBlock { try? FileManager.default.removeItem(at: self.group) }
    finished = []
    announced = []
  }

  func model(
    _ providers: [SharedProvider], snapshot: Data? = snapshotJSON(updated: noon),
    voiceOver: Bool = false, free: Int64 = 100 << 30
  ) throws -> ShareSheetModel {
    try makeSheetModel(
      group: group, providers, snapshot: snapshot, voiceOver: voiceOver, free: free,
      finish: { [unowned self] in self.finished.append($0) },
      announce: { [unowned self] in self.announced.append($0) })
  }

  func eventually(_ what: String, _ condition: @escaping @MainActor () -> Bool) async {
    for _ in 0..<500 {
      if condition() { return }
      try? await Task.sleep(nanoseconds: 4_000_000)
    }
    XCTFail("never: \(what)")
  }

  /// The confirmed batches under the inbox, as manifests.
  func confirmed() throws -> [[String: Any]] {
    let inbox = group.appendingPathComponent("share-inbox")
    var found: [[String: Any]] = []
    let walker = FileManager.default.enumerator(at: inbox, includingPropertiesForKeys: nil)
    for case let url as URL in walker ?? FileManager.DirectoryEnumerator()
    where url.lastPathComponent == "manifest.json" {
      let json = try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
      if json?["phase"] as? String == "confirmed" { found.append(json!) }
    }
    return found
  }

  func pendingNames() -> [String] {
    let pending = group.appendingPathComponent("share-inbox/pending")
    return (try? FileManager.default.contentsOfDirectory(atPath: pending.path)) ?? []
  }

  // MARK: gate

  func test_nothing_is_loaded_or_copied_when_there_is_no_snapshot() async throws {
    let photo = StubProvider()
    let m = try model([photo], snapshot: nil)
    await m.start()
    XCTAssertEqual(m.screen, .blocked(.openAppOnce))
    XCTAssertEqual(photo.loads, 0)
    XCTAssertFalse(FileManager.default.fileExists(atPath: group.appendingPathComponent("share-inbox").path))
  }

  func test_nobody_signed_in_says_so() async throws {
    let m = try model([StubProvider()], snapshot: snapshotJSON(updated: noon, accounts: []))
    await m.start()
    XCTAssertEqual(m.screen, .blocked(.signIn))
  }

  func test_a_stale_snapshot_says_to_open_the_app() async throws {
    let old = noon.addingTimeInterval(-31 * 86_400)
    let m = try model([StubProvider()], snapshot: snapshotJSON(updated: old))
    await m.start()
    XCTAssertEqual(m.screen, .blocked(.openAppOnce))
  }

  func test_a_share_of_nothing_but_documents_cannot_be_added() async throws {
    let m = try model([StubProvider(types: ["com.adobe.pdf"], name: "Report.pdf")])
    await m.start()
    XCTAssertEqual(m.screen, .blocked(.nothingToAdd))
    XCTAssertTrue(pendingNames().isEmpty)
  }

  // MARK: the sheet

  func test_the_sheet_counts_photos_and_videos() async throws {
    let movie = StubProvider(types: ["com.apple.quicktime-movie"], name: "clip")
    let m = try model([StubProvider(name: "a"), movie])
    await m.start()
    XCTAssertEqual(m.screen, .sheet)
    XCTAssertEqual(m.countsText, "1 photo and 1 video")
  }

  func test_after_the_copy_the_line_says_the_size_and_only_photos_have_a_picture() async throws {
    let movie = StubProvider(types: ["com.apple.quicktime-movie"], name: "clip")
    let m = try model([StubProvider(name: "a"), movie])
    await m.start()
    XCTAssertTrue(m.summaryText.hasPrefix("1 photo and 1 video, "))
    XCTAssertEqual(m.totalBytes, 2048)
    XCTAssertEqual(m.pictures.map { $0 != nil }, [true, false])
  }

  func test_the_strip_decodes_a_real_picture_and_gives_up_on_anything_else() async throws {
    let drawn = UIGraphicsImageRenderer(size: CGSize(width: 40, height: 30)).image { context in
      UIColor.red.setFill()
      context.fill(CGRect(x: 0, y: 0, width: 40, height: 30))
    }
    let real = group.appendingPathComponent("real.jpg")
    try XCTUnwrap(drawn.jpegData(compressionQuality: 0.8)).write(to: real)
    let broken = group.appendingPathComponent("broken.jpg")
    try Data(repeating: 0x5A, count: 1024).write(to: broken)

    let picture = await ShareThumbnail.load(real)
    XCTAssertNotNil(picture)
    let none = await ShareThumbnail.load(broken)
    XCTAssertNil(none)
    let gone = await ShareThumbnail.load(group.appendingPathComponent("gone.jpg"))
    XCTAssertNil(gone)
    let tooLarge = await ShareThumbnail.load(real, largest: 10)
    XCTAssertNil(tooLarge)
  }

  func test_one_account_needs_no_choice_and_add_confirms() async throws {
    let m = try model([StubProvider(name: "a")])
    await m.start()
    XCTAssertEqual(m.account?.label, "Ada on home.example")
    XCTAssertTrue(m.canAdd)
    m.add()
    XCTAssertEqual(m.screen, .saved)
    let batches = try confirmed()
    XCTAssertEqual(batches.count, 1)
    XCTAssertTrue(pendingNames().isEmpty)
    XCTAssertEqual((batches[0]["choices"] as? [String: Any])?["album"] as? String, nil)
  }

  func test_the_last_screen_closes_itself_without_voiceover() async throws {
    let m = try model([StubProvider()])
    await m.start()
    m.add()
    await eventually("finished") { !self.finished.isEmpty }
    XCTAssertEqual(finished, [true])
    XCTAssertTrue(announced.isEmpty)
  }

  func test_with_voiceover_the_last_screen_is_announced_and_stays_until_done() async throws {
    let m = try model([StubProvider()], voiceOver: true)
    await m.start()
    m.add()
    try await Task.sleep(nanoseconds: 50_000_000)
    XCTAssertEqual(announced, ["1 photo is not uploaded yet. Open Stube Photos to start the upload."])
    XCTAssertEqual(m.screen, .saved)
    XCTAssertTrue(finished.isEmpty, "it does not close by itself")
    m.done()
    XCTAssertEqual(finished, [true])
  }

  func test_add_during_the_copy_waits_blocks_the_swipe_and_confirms_when_it_ends() async throws {
    let held = HeldProvider()
    let m = try model([held])
    let started = Task { await m.start() }
    await eventually("sheet") { m.screen == .sheet }
    XCTAssertTrue(m.canAdd, "Add is possible while the copy runs")
    XCTAssertFalse(m.locksDismissal)
    m.add()
    XCTAssertTrue(m.adding)
    XCTAssertTrue(m.locksDismissal)
    XCTAssertTrue(try confirmed().isEmpty, "nothing is confirmed while it copies")
    XCTAssertEqual(m.screen, .sheet)
    held.release()
    await started.value
    XCTAssertEqual(m.screen, .saved)
    XCTAssertFalse(m.locksDismissal)
    XCTAssertEqual(try confirmed().count, 1)
  }

  func test_cancel_before_add_deletes_the_copies_and_confirms_nothing() async throws {
    let held = HeldProvider()
    let m = try model([held])
    let started = Task { await m.start() }
    await eventually("sheet") { m.screen == .sheet }
    m.cancel()
    XCTAssertEqual(finished, [false])
    held.release()
    await started.value
    XCTAssertTrue(try confirmed().isEmpty)
    XCTAssertTrue(pendingNames().isEmpty, "the copies are gone")
  }

  func test_cancel_while_adding_is_kept_and_deletes_the_copies() async throws {
    let held = HeldProvider()
    let m = try model([held])
    let started = Task { await m.start() }
    await eventually("sheet") { m.screen == .sheet }
    m.add()
    m.cancel()
    held.release()
    await started.value
    XCTAssertEqual(finished, [false])
    XCTAssertTrue(try confirmed().isEmpty)
    XCTAssertTrue(pendingNames().isEmpty)
  }

  func test_while_the_copy_runs_it_says_which_item() async throws {
    let held = HeldProvider()
    let m = try model([held, StubProvider(name: "b")])
    let started = Task { await m.start() }
    await eventually("sheet") { m.screen == .sheet }
    XCTAssertEqual(m.preparingText, "Preparing 1 of 2…")
    held.release()
    await started.value
    XCTAssertNil(m.preparingText)
  }

  // MARK: accounts and albums

  func twoAccounts(sameLabel: Bool = false, active: String = "ada") -> Data {
    snapshotJSON(
      updated: noon,
      accounts: [
        accountEntry(account: "ada", label: "Ada on home.example", albums: [albumEntry("a1", "Holiday")]),
        accountEntry(
          account: "grace", label: sameLabel ? "Ada on home.example" : "Grace on home.example",
          signIn: "s2", albums: [albumEntry("g1", "Garden")]),
      ], active: ["server": "https://home.example", "account": active])
  }

  func test_several_accounts_start_on_the_one_that_was_in_front() async throws {
    let m = try model([StubProvider()], snapshot: twoAccounts(active: "grace"))
    await m.start()
    XCTAssertEqual(m.account?.account, "grace")
    XCTAssertTrue(m.canAdd)
  }

  func test_accounts_that_read_the_same_must_be_chosen_before_add() async throws {
    let m = try model([StubProvider()], snapshot: twoAccounts(sameLabel: true))
    await m.start()
    XCTAssertNil(m.account)
    XCTAssertTrue(m.needsAccountChoice)
    XCTAssertFalse(m.canAdd)
    m.add()
    XCTAssertEqual(m.screen, .sheet)
    m.chooseAccount(m.accounts[1])
    XCTAssertTrue(m.canAdd)
  }

  func test_an_album_goes_into_the_choices_and_a_new_account_drops_it() async throws {
    let m = try model([StubProvider()], snapshot: twoAccounts())
    await m.start()
    m.showAlbums()
    XCTAssertEqual(m.screen, .albums)
    m.chooseAlbum(m.account?.albums.first)
    XCTAssertEqual(m.screen, .sheet)
    XCTAssertEqual(m.album?.name, "Holiday")
    m.chooseAccount(m.accounts[1])
    XCTAssertNil(m.album)
    m.chooseAccount(m.accounts[0])
    m.showAlbums()
    m.chooseAlbum(m.account?.albums.first)
    m.add()
    let batches = try confirmed()
    XCTAssertEqual((batches.first?["choices"] as? [String: Any])?["album"] as? String, "a1")
  }

  // MARK: the snapshot moved under the sheet

  func test_accounts_that_changed_before_add_confirm_nothing_and_delete_the_copies() async throws {
    let m = try model([StubProvider()])
    await m.start()
    try writeSnapshot(snapshotJSON(updated: noon, generation: 5), in: group)
    m.add()
    XCTAssertEqual(m.screen, .blocked(.accountsChanged))
    XCTAssertTrue(try confirmed().isEmpty)
    XCTAssertTrue(pendingNames().isEmpty)
    m.close()
    XCTAssertEqual(finished, [false])
  }

  func test_a_new_sign_in_before_add_is_the_same() async throws {
    let m = try model([StubProvider()])
    await m.start()
    let other = [accountEntry(signIn: "s2")]
    try writeSnapshot(snapshotJSON(updated: noon, generation: 4, accounts: other), in: group)
    m.add()
    XCTAssertEqual(m.screen, .blocked(.accountsChanged))
    XCTAssertTrue(try confirmed().isEmpty)
  }

  // MARK: left out

  func test_what_was_left_out_is_said_by_name() async throws {
    let m = try model([
      StubProvider(name: "ok"), StubProvider(types: ["com.adobe.pdf"], name: "Report.pdf"),
    ])
    await m.start()
    XCTAssertEqual(m.notes, ["1 item is not a photo or video and was left out: Report.pdf"])
  }

  func test_with_no_room_for_anything_add_stays_off_and_says_why() async throws {
    let m = try model([StubProvider(name: "big", bytes: 2048)], free: 0)
    await m.start()
    XCTAssertEqual(m.screen, .sheet)
    XCTAssertTrue(m.copyDone)
    XCTAssertFalse(m.canAdd)
    XCTAssertEqual(m.notes, ["Not enough space on this iPhone for 1 item: big.jpeg"])
  }

  func test_an_unreadable_item_is_named_and_the_rest_goes_on() async throws {
    let bad = StubProvider(name: "bad")
    bad.failure = ChunkedCopier.Failure.cannotRead
    let m = try model([bad, StubProvider(name: "good")])
    await m.start()
    XCTAssertEqual(m.notes, ["1 item could not be read and was left out: bad.jpeg"])
    XCTAssertTrue(m.canAdd)
  }

  func test_a_write_that_failed_is_not_blamed_on_the_photo() async throws {
    let bad = StubProvider(name: "bad")
    bad.failure = ChunkedCopier.Failure.cannotWrite
    let m = try model([bad, StubProvider(name: "good")])
    await m.start()
    XCTAssertEqual(m.notes, ["1 item could not be saved and was left out: bad.jpeg"])
  }

  func test_cancel_reaches_a_load_that_is_still_coming_from_the_cloud() async throws {
    let progress = Progress(totalUnitCount: 1)
    let cloud = SystemProvider(typeIdentifiers: ["public.jpeg"], suggestedName: "cloud") { _, done in
      progress.cancellationHandler = { done(nil, NSError(domain: NSCocoaErrorDomain, code: 3072)) }
      return progress
    }
    let m = try model([cloud])
    let started = Task { await m.start() }
    await eventually("sheet") { m.screen == .sheet }
    try await Task.sleep(nanoseconds: 50_000_000)
    m.cancel()
    await started.value
    XCTAssertTrue(progress.isCancelled, "Cancel does not wait for the download")
    XCTAssertEqual(finished, [false])
    XCTAssertTrue(pendingNames().isEmpty)
  }

  // MARK: the last screen tells the truth

  func test_an_item_that_fails_after_add_is_named_on_the_last_screen_which_does_not_close() async throws {
    let held = HeldProvider(name: "held")
    let bad = StubProvider(name: "bad")
    bad.failure = ChunkedCopier.Failure.cannotRead
    let m = try model([held, bad])
    let started = Task { await m.start() }
    await eventually("sheet") { m.screen == .sheet }
    m.add()
    held.release()
    await started.value
    XCTAssertEqual(m.screen, .saved)
    XCTAssertEqual(m.notes, ["1 item could not be read and was left out: bad.jpeg"])
    XCTAssertTrue(m.holdsLastScreen)
    XCTAssertEqual(m.savedText, "1 photo is not uploaded yet. Open Stube Photos to start the upload.")
    try await Task.sleep(nanoseconds: 80_000_000)
    XCTAssertTrue(finished.isEmpty, "it waits for Done")
    m.done()
    XCTAssertEqual(finished, [true])
  }

  func test_notes_that_were_on_screen_before_add_do_not_hold_the_last_screen() async throws {
    let m = try model([StubProvider(name: "a"), StubProvider(types: ["com.adobe.pdf"], name: "Report.pdf")])
    await m.start()
    XCTAssertEqual(m.notes.count, 1)
    m.add()
    XCTAssertFalse(m.holdsLastScreen)
    await eventually("closes") { !self.finished.isEmpty }
    XCTAssertEqual(finished, [true])
  }

  func test_voiceover_hears_the_notes_too() async throws {
    let held = HeldProvider(name: "held")
    let bad = StubProvider(name: "bad")
    bad.failure = ChunkedCopier.Failure.cannotRead
    let m = try model([held, bad], voiceOver: true)
    let started = Task { await m.start() }
    await eventually("sheet") { m.screen == .sheet }
    m.add()
    held.release()
    await started.value
    XCTAssertEqual(
      announced,
      [
        "1 photo is not uploaded yet. Open Stube Photos to start the upload. "
          + "1 item could not be read and was left out: bad.jpeg"
      ])
  }

  func test_the_counts_follow_what_was_staged() async throws {
    let bad = StubProvider(name: "bad")
    bad.failure = ChunkedCopier.Failure.noSpace
    let m = try model([StubProvider(name: "ok"), bad])
    XCTAssertEqual(m.countsText, "No photos or videos", "before the share is read")
    await m.start()
    XCTAssertEqual(m.countsText, "1 photo")
    m.add()
    XCTAssertEqual(m.savedText, "1 photo is not uploaded yet. Open Stube Photos to start the upload.")
  }

  func test_when_nothing_could_be_copied_it_does_not_say_one_photo() async throws {
    let m = try model([StubProvider(name: "big", bytes: 2048)], free: 0)
    await m.start()
    XCTAssertEqual(m.countsText, "No photos or videos")
    XCTAssertFalse(m.canAdd)
  }

  // MARK: the lease

  @MainActor final class Ticker {
    var waiters: [CheckedContinuation<Void, Never>] = []
    func sleep(_ seconds: TimeInterval) async {
      await withCheckedContinuation { waiters.append($0) }
    }
    func fire() {
      let now = waiters
      waiters = []
      now.forEach { $0.resume() }
    }
  }

  func test_a_sheet_that_stays_open_keeps_its_copies_from_another_shares_sweep() async throws {
    var clock = noon
    let ticker = Ticker()
    let m = try makeSheetModel(
      group: group, [StubProvider()], now: { clock }, leaseSleep: { await ticker.sleep($0) })
    await m.start()
    XCTAssertEqual(m.screen, .sheet)
    XCTAssertTrue(m.copyDone)
    await eventually("the sheet waits on its lease timer") { !ticker.waiters.isEmpty }
    for _ in 0..<60 {  // five minutes, a tick every five seconds
      clock = clock.addingTimeInterval(5)
      ticker.fire()
      await eventually("the next tick is waited for") { !ticker.waiters.isEmpty }
    }
    var other = ShareStager(group: group)
    other.now = { clock }
    other.sweepStalePending()
    XCTAssertEqual(pendingNames().count, 1, "the batch of the open sheet is still there")
    m.add()
    XCTAssertEqual(m.screen, .saved)
    XCTAssertEqual(try confirmed().count, 1)
  }

  func test_without_the_timer_the_same_wait_would_lose_the_copies() async throws {
    var clock = noon
    let m = try makeSheetModel(
      group: group, [StubProvider()], now: { clock }, leaseSleep: { _ in try? await Task.sleep(nanoseconds: 3_600_000_000_000) })
    await m.start()
    clock = clock.addingTimeInterval(300)
    var other = ShareStager(group: group)
    other.now = { clock }
    other.sweepStalePending()
    XCTAssertTrue(pendingNames().isEmpty, "this is what the timer prevents")
    m.add()
    XCTAssertEqual(m.screen, .blocked(.cannotSave))
  }

  // MARK: words

  // MARK: languages

  private func german(account tag: String?, preferred: [String] = ["en-US"]) throws -> ShareSheetModel {
    addTeardownBlock { ShareStrings.form = .english }
    var entry = accountEntry()
    if let tag { entry["language"] = tag }
    return try makeSheetModel(
      group: group, [StubProvider()], snapshot: snapshotJSON(updated: noon, accounts: [entry]),
      preferred: preferred)
  }

  func test_the_sheet_speaks_the_language_chosen_for_the_account() async throws {
    for (tag, form, ask) in [
      ("de", ShareForm.german, "Wähle das Konto, zu dem sie hinzugefügt werden."),
      ("de-x-formal", ShareForm.germanFormal, "Wählen Sie das Konto, zu dem sie hinzugefügt werden."),
    ] {
      let m = try german(account: tag)
      await m.start()
      XCTAssertEqual(m.form, form)
      XCTAssertEqual(ShareStrings.title, "Zu Stube Photos hinzufügen")
      XCTAssertEqual(ShareStrings.chooseAccount, ask)
      XCTAssertTrue(m.summaryText.hasPrefix("1 Foto, "), m.summaryText)
      m.cancel()
    }
  }

  func test_without_a_choice_the_sheet_speaks_the_phones_language() async throws {
    let m = try german(account: nil, preferred: ["fr-FR", "de-DE", "en-US"])
    XCTAssertEqual(m.form, .german)
    await m.start()
    XCTAssertEqual(m.form, .german)
    XCTAssertEqual(ShareStrings.cancel, "Abbrechen")
  }

  func test_an_account_in_english_stays_english_on_a_german_phone() async throws {
    let m = try german(account: "en", preferred: ["de-DE"])
    await m.start()
    XCTAssertEqual(m.form, .english)
    XCTAssertEqual(ShareStrings.cancel, "Cancel")
  }

  func test_german_words_for_counts_names_and_sizes() {
    addTeardownBlock { ShareStrings.form = .english }
    ShareStrings.form = .german
    XCTAssertEqual(ShareStrings.counts(photos: 2, videos: 1), "2 Fotos und 1 Video")
    XCTAssertEqual(ShareStrings.listed(["a", "b", "c", "d", "e"]), "a, b, c und 2 weitere")
    XCTAssertEqual(
      ShareStrings.notMedia(["Unnamed item"]),
      "1 Objekt ist kein Foto oder Video und wurde ausgelassen: Objekt ohne Namen")
    XCTAssertEqual(ShareStrings.size(57_700_000), "57,7 MB")
  }

  func test_counts() {
    XCTAssertEqual(ShareStrings.counts(photos: 3, videos: 0), "3 photos")
    XCTAssertEqual(ShareStrings.counts(photos: 1, videos: 0), "1 photo")
    XCTAssertEqual(ShareStrings.counts(photos: 0, videos: 2), "2 videos")
    XCTAssertEqual(ShareStrings.counts(photos: 2, videos: 1), "2 photos and 1 video")
  }

  func test_a_long_list_of_names_is_cut_after_three() {
    XCTAssertEqual(ShareStrings.listed(["a", "b", "c"]), "a, b, c")
    XCTAssertEqual(ShareStrings.listed(["a", "b", "c", "d", "e"]), "a, b, c and 2 more")
  }
}
