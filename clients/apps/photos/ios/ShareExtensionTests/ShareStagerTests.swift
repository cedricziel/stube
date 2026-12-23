import XCTest


final class ShareStagerTests: XCTestCase {
  var group: URL!

  override func setUpWithError() throws {
    group = try makeGroup()
    addTeardownBlock { try? FileManager.default.removeItem(at: self.group) }
  }

  func stager(
    now: @escaping () -> Date = { noon }, free: Int64? = 100 << 30,
    renamer: ((URL, URL) throws -> Void)? = nil
  ) -> ShareStager {
    var s = ShareStager(group: group)
    s.now = now
    s.freeSpace = { _ in free }
    s.freeSpaceFloor = 1 << 30
    if let renamer { s.renamer = renamer }
    return s
  }

  func plan(_ providers: [SharedProvider]) -> ItemPlanner.Plan { ItemPlanner.plan(providers) }

  // MARK: activation and types

  func test_activation_rule_is_not_truepredicate() throws {
    let plist = URL(fileURLWithPath: #filePath)
      .deletingLastPathComponent().deletingLastPathComponent()
      .appendingPathComponent("ShareExtension/Info.plist")
    let info = try XCTUnwrap(
      PropertyListSerialization.propertyList(from: Data(contentsOf: plist), format: nil)
        as? [String: Any])
    let extensionInfo = try XCTUnwrap(info["NSExtension"] as? [String: Any])
    let attributes = try XCTUnwrap(extensionInfo["NSExtensionAttributes"] as? [String: Any])
    let rule = try XCTUnwrap(attributes["NSExtensionActivationRule"])
    XCTAssertTrue(rule is [String: Any], "a dictionary rule, never the string TRUEPREDICATE")
    XCTAssertFalse(String(describing: rule).contains("TRUEPREDICATE"))
  }

  func test_unsupported_provider_is_left_out() {
    let document = StubProvider(types: ["com.adobe.pdf"], name: "Report.pdf")
    let link = StubProvider(types: ["public.url"], name: nil)
    let photo = StubProvider(types: ["public.jpeg"], name: "beach")
    let planned = plan([document, photo, link])
    XCTAssertEqual(planned.items.map(\.displayName), ["beach.jpeg"])
    XCTAssertEqual(planned.notMedia, ["Report.pdf", "Unnamed item"])
    XCTAssertEqual(document.loads + link.loads + photo.loads, 0, "planning loads nothing")
  }

  func test_the_providers_own_best_type_is_chosen_not_a_conversion() {
    let heic = StubProvider(types: ["public.heic", "public.jpeg"], name: "IMG_1")
    let planned = plan([heic])
    XCTAssertEqual(planned.items.first?.typeIdentifier, "public.heic")
    XCTAssertEqual(planned.items.first?.displayName, "IMG_1.heic")
    XCTAssertEqual(planned.items.first?.mediaType, "image/heic")
  }

  func test_more_than_a_hundred_items_are_counted_and_not_staged() {
    let providers = (0..<103).map { StubProvider(name: "p\($0)") }
    let planned = plan(providers)
    XCTAssertEqual(planned.items.count, 100)
    XCTAssertEqual(planned.overCap, 3)
  }

  // MARK: copying

  func test_heic_is_copied_without_conversion() async throws {
    let heic = StubProvider(types: ["public.heic"], name: "IMG_7", bytes: 3 * 1024 * 1024 + 17)
    heic.fill = 0xC3
    let batch = try await stager().stage(plan([heic]))
    let file = batch.directory.appendingPathComponent(try XCTUnwrap(batch.files.first).id)
    let copied = try Data(contentsOf: file)
    XCTAssertEqual(copied.count, 3 * 1024 * 1024 + 17)
    XCTAssertTrue(copied.allSatisfy { $0 == 0xC3 }, "the bytes are the sender's, untouched")
    XCTAssertEqual(batch.files.first?.size, Int64(copied.count))
    XCTAssertEqual(batch.files.first?.mediaType, "image/heic")
  }

  func test_copy_peak_memory_does_not_grow_with_file_size() async throws {
    var peaks: [Int64] = []
    for megabytes in [1, 256] {
      let before = residentBytes()
      let provider = StubProvider(types: ["public.mpeg-4"], name: "clip", bytes: megabytes << 20)
      var highest = before
      let batch = try await stager().stage(plan([provider])) { _, _ in
        highest = max(highest, self.residentBytes())
        return true
      }
      stager().discard(batch)
      peaks.append(highest - before)
    }
    XCTAssertLessThan(peaks[1], 32 << 20, "256 MiB copied with a small, fixed footprint")
    XCTAssertLessThan(peaks[1] - peaks[0], 24 << 20, "and not one that grows with the size")
  }

  func test_the_directory_names_are_the_apps_own() {
    XCTAssertEqual(StagingKey.of("https://home.example"), "b155cac20653562c08a47864fb7ba742")
    XCTAssertEqual(StagingKey.of("ada"), "fdee430d40bd57deeac186cd9790033d")
  }

  func test_the_copier_never_holds_more_than_one_chunk() throws {
    let source = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try Data(repeating: 1, count: 1_000_000).write(to: source)
    let target = group.appendingPathComponent("out")
    var steps = 0
    let written = try ChunkedCopier(chunkSize: 64 * 1024).copy(from: source, to: target) { _ in
      steps += 1
      return true
    }
    XCTAssertEqual(written, 1_000_000)
    XCTAssertEqual(steps, 16, "ceil(1,000,000 / 65,536) pieces")
  }

  func test_a_cancelled_copy_leaves_nothing() async throws {
    let provider = StubProvider(types: ["public.mpeg-4"], name: "clip", bytes: 8 << 20)
    do {
      _ = try await stager().stage(plan([provider])) { _, _ in false }
      XCTFail("a cancelled copy must throw")
    } catch ChunkedCopier.Failure.cancelled {
    }
    let pending = group.appendingPathComponent("share-inbox/pending")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: pending.path), [])
  }

  func test_an_unreadable_item_is_left_out_and_the_others_stay() async throws {
    let bad = StubProvider(name: "gone")
    bad.failure = CocoaError(.fileReadNoSuchFile)
    let good = StubProvider(name: "ok")
    let batch = try await stager().stage(plan([bad, good]))
    XCTAssertEqual(batch.files.map(\.displayName), ["ok.jpeg"])
    XCTAssertEqual(batch.leftOut.couldNotRead, ["gone.jpeg"])
  }

  func test_an_item_with_no_room_is_left_out_by_name() async throws {
    let big = StubProvider(name: "big", bytes: 2 << 20)
    let batch = try await stager(free: (1 << 30) + (1 << 20)).stage(plan([big]))
    XCTAssertTrue(batch.files.isEmpty)
    XCTAssertEqual(batch.leftOut.noSpace, ["big.jpeg"])
  }

  func test_live_photo_parts_are_plain_items() async throws {
    // Without the device spike (task 5.1) a Live Photo is whatever the sender hands over: two
    // providers, a still and a movie, are two files. Nothing here claims to know it was one photo.
    let still = StubProvider(types: ["public.heic"], name: "IMG_5")
    let motion = StubProvider(types: ["com.apple.quicktime-movie"], name: "IMG_5")
    let batch = try await stager().stage(plan([still, motion]))
    XCTAssertEqual(batch.files.count, 2)
    XCTAssertEqual(Set(batch.files.map(\.id)).count, 2)
  }

  // MARK: lease

  func test_the_lease_is_renewed_while_a_long_copy_goes_on() async throws {
    var clock = noon
    let provider = StubProvider(types: ["public.mpeg-4"], name: "long", bytes: 4 << 20)
    var seen: [String] = []
    let s = stager(now: { clock })
    let batch = try await s.stage(plan([provider])) { _, _ in
      clock = clock.addingTimeInterval(6)
      let lease = try? String(contentsOf: self.leasePath(self.group))
      if let lease, seen.last != lease { seen.append(lease) }
      return true
    }
    XCTAssertGreaterThan(seen.count, 1, "the lease moved on while bytes were still being copied")
    XCTAssertTrue(FileManager.default.fileExists(atPath: batch.directory.appendingPathComponent("lease").path))
  }

  func leasePath(_ group: URL) -> URL {
    let pending = group.appendingPathComponent("share-inbox/pending")
    let id = try! FileManager.default.contentsOfDirectory(atPath: pending.path).first!
    return pending.appendingPathComponent(id).appendingPathComponent("lease")
  }

  // MARK: commit

  func test_the_manifest_is_unconfirmed_until_the_person_confirms() async throws {
    let batch = try await stager().stage(plan([StubProvider()]))
    // What a killed extension leaves: copies and a lease, no manifest, nothing the app takes.
    XCTAssertFalse(
      FileManager.default.fileExists(atPath: batch.directory.appendingPathComponent("manifest.json").path))
    XCTAssertTrue(FileManager.default.fileExists(atPath: batch.directory.appendingPathComponent("lease").path))
    let account = account()
    let under = group.appendingPathComponent(
      "share-inbox/\(StagingKey.of(account.server))/\(StagingKey.of(account.account))")
    XCTAssertFalse(FileManager.default.fileExists(atPath: under.path))
  }

  func test_unconfirmed_manifest_is_never_picked_up() async throws {
    // The moment a killed extension would leave behind: the batch is already in its account's
    // folder with an `unconfirmed` manifest, and the commit (the confirmed manifest) has not
    // happened. Looked at from where the app looks, there is nothing to take.
    var moments: [(confirmed: Int, phases: [String])] = []
    var moves = 0
    let s = stager(renamer: { from, to in
      moves += 1
      if moves == 3 {
        let all = try self.manifests(in: self.group)
        moments.append((all.filter { $0["phase"] as? String == "confirmed" }.count,
                        all.compactMap { $0["phase"] as? String }))
      }
      try ShareStager.systemRename(from, to)
    })
    let batch = try await s.stage(plan([StubProvider()]))
    _ = try s.commit(
      batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
      reread: { usable() })
    XCTAssertEqual(moments.count, 1)
    XCTAssertEqual(moments[0].confirmed, 0)
    XCTAssertEqual(moments[0].phases, ["unconfirmed"])
  }

  func test_manifest_is_written_by_atomic_rename() async throws {
    var renames: [(String, String, Bool, Bool)] = []
    let s = stager(renamer: { from, to in
      if to.lastPathComponent == "manifest.json" {
        let whole = (try? JSONSerialization.jsonObject(with: Data(contentsOf: from))) != nil
        renames.append(
          (from.lastPathComponent, to.lastPathComponent, whole,
            FileManager.default.fileExists(atPath: to.path)))
      }
      try ShareStager.systemRename(from, to)
    })
    let batch = try await s.stage(plan([StubProvider()]))
    _ = try s.commit(
      batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
      reread: { usable() })
    XCTAssertEqual(renames.count, 2, "the unconfirmed and the confirmed manifest")
    XCTAssertTrue(renames.allSatisfy { $0.0 == "manifest.json.tmp" && $0.2 }, "whole before the rename")
    XCTAssertEqual(renames.map(\.3), [false, true], "the confirmed one replaces the earlier one")
  }

  func test_a_confirmed_batch_is_where_the_app_looks_and_holds_no_lease() async throws {
    let batch = try await stager().stage(plan([StubProvider(), StubProvider(name: "two")]))
    let manifest = try stager().commit(
      batch, account: account(), generation: 4,
      choices: ConfirmedChoices(albumId: "stube:photos:album:00000000-0000-4000-8000-000000000001"),
      reread: { usable() })
    XCTAssertEqual(manifest.phase, .confirmed)
    let found = try confirmedManifests(in: group)
    XCTAssertEqual(found.count, 1)
    let json = found[0]
    XCTAssertEqual(json["batch_id"] as? String, batch.id)
    XCTAssertEqual(json["household_id"] as? String, "h1")
    XCTAssertEqual(json["sign_in"] as? String, "s1")
    XCTAssertEqual((json["items"] as? [Any])?.count, 2)
    let choices = json["choices"] as? [String: Any]
    XCTAssertEqual(choices?["role"] as? String, "owner")
    XCTAssertTrue(choices?["ack"] is NSNull, "the extension never records an audience acknowledgement")
    XCTAssertEqual(choices?["cellular"] as? Bool, false)
    let directory = group.appendingPathComponent(
      "share-inbox/\(StagingKey.of("https://home.example"))/\(StagingKey.of("ada"))/\(batch.id)")
    XCTAssertFalse(FileManager.default.fileExists(atPath: directory.appendingPathComponent("lease").path))
    XCTAssertFalse(FileManager.default.fileExists(atPath: batch.directory.path), "moved, not copied")
  }

  func test_changed_snapshot_generation_at_confirm_writes_no_confirmed_manifest_and_deletes_the_unconfirmed_staged_bytes()
    async throws
  {
    let batch = try await stager().stage(plan([StubProvider(bytes: 4096)]))
    XCTAssertThrowsError(
      try stager().commit(
        batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
        reread: { usable(generation: 5) })
    ) { XCTAssertEqual($0 as? CommitFailure, .snapshotChanged) }
    XCTAssertEqual(try confirmedManifests(in: group).count, 0)
    XCTAssertEqual(try regularFiles(in: group.appendingPathComponent("share-inbox")).count, 0)
  }

  func test_a_sign_in_that_changed_is_a_changed_snapshot() async throws {
    let batch = try await stager().stage(plan([StubProvider()]))
    XCTAssertThrowsError(
      try stager().commit(
        batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
        reread: { usable(accounts: [account(signIn: "s2")]) }))
    XCTAssertEqual(try confirmedManifests(in: group).count, 0)
  }

  func test_a_manifest_made_for_the_golden_fixture_is_byte_identical() throws {
    let manifest = StagedManifest(
      batchId: "11111111-2222-4333-8444-555555555555", server: "https://home.example",
      account: "ada", phase: .confirmed,
      createdAt: Date(timeIntervalSince1970: 1_798_027_200),
      confirmedAt: Date(timeIntervalSince1970: 1_798_027_260), householdId: "h1", signIn: "s1",
      choices: ConfirmedChoices(albumId: nil),
      items: [StagedFile(id: "i0", displayName: "IMG_1.heic", mediaType: "image/heic", size: 1024)])
    let fixture = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent("Fixtures/confirmed-manifest.json")
    let expected = try String(contentsOf: fixture).trimmingCharacters(in: .whitespacesAndNewlines)
    XCTAssertEqual(String(data: try manifest.json(), encoding: .utf8), expected)
  }

  // MARK: helpers

  func manifests(in group: URL) throws -> [[String: Any]] {
    try regularFiles(in: group.appendingPathComponent("share-inbox")).compactMap { url in
      guard url.lastPathComponent == "manifest.json" else { return nil }
      return try JSONSerialization.jsonObject(with: Data(contentsOf: url)) as? [String: Any]
    }
  }

  func confirmedManifests(in group: URL) throws -> [[String: Any]] {
    try manifests(in: group).filter { $0["phase"] as? String == "confirmed" }
  }

  func regularFiles(in root: URL) throws -> [URL] {
    guard let walker = FileManager.default.enumerator(at: root, includingPropertiesForKeys: [.isRegularFileKey])
    else { return [] }
    return walker.compactMap { $0 as? URL }.filter {
      (try? $0.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile) == true
    }
  }

  func residentBytes() -> Int64 {
    var info = mach_task_basic_info()
    var count = mach_msg_type_number_t(MemoryLayout<mach_task_basic_info>.size / MemoryLayout<natural_t>.size)
    let result = withUnsafeMutablePointer(to: &info) {
      $0.withMemoryRebound(to: integer_t.self, capacity: Int(count)) {
        task_info(mach_task_self_, task_flavor_t(MACH_TASK_BASIC_INFO), $0, &count)
      }
    }
    return result == KERN_SUCCESS ? Int64(info.resident_size) : 0
  }

  // MARK: review round: refreshed albums, backup, cancel, full disk, total

  func test_a_refreshed_album_list_does_not_throw_the_share_away() async throws {
    let batch = try await stager().stage(plan([StubProvider()]))
    let refreshed = account(
      albums: [SnapshotAccount.Album(id: "a9", name: "Renamed", seenAt: noon.addingTimeInterval(60))])
    let manifest = try stager().commit(
      batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
      reread: { usable(accounts: [refreshed]) })
    XCTAssertEqual(manifest.phase, .confirmed)
    XCTAssertEqual(try confirmedManifests(in: group).count, 1)
  }

  func test_a_renamed_account_label_is_the_same_sign_in() {
    var other = account()
    other = SnapshotAccount(
      server: other.server, account: other.account, household: other.household, signIn: other.signIn,
      label: "Ada (renamed)", albums: [])
    XCTAssertTrue(account().isSameSignIn(as: other))
    XCTAssertFalse(account().isSameSignIn(as: account(household: "h2")))
    XCTAssertFalse(account().isSameSignIn(as: account(signIn: "s2")))
  }

  func test_staging_is_excluded_from_backup_before_the_first_byte() async throws {
    var seenAtExclusion: [String] = []
    var s = stager()
    s.excludeFromBackup = { folder in
      seenAtExclusion = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
      try ShareStager.systemExclude(folder)
    }
    _ = try await s.stage(plan([StubProvider()]))
    XCTAssertEqual(seenAtExclusion, [], "nothing was in the inbox yet")
    let values = try s.inbox.resourceValues(forKeys: [.isExcludedFromBackupKey])
    XCTAssertEqual(values.isExcludedFromBackup, true)
  }

  func test_when_backup_exclusion_cannot_be_set_nothing_is_staged() async throws {
    var s = stager()
    s.excludeFromBackup = { _ in throw NSError(domain: NSCocoaErrorDomain, code: 513) }
    let provider = StubProvider()
    do {
      _ = try await s.stage(plan([provider]))
      XCTFail("must not stage")
    } catch {
      XCTAssertEqual(error as? ChunkedCopier.Failure, .cannotWrite)
    }
    XCTAssertEqual(provider.loads, 0)
    XCTAssertEqual(try regularFiles(in: group.appendingPathComponent("share-inbox")).count, 0)
  }

  func test_cancelling_the_task_cancels_the_systems_progress_and_ends_the_load() async throws {
    let progress = Progress(totalUnitCount: 10)
    var completion: ((URL?, Error?) -> Void)?
    let provider = SystemProvider(typeIdentifiers: ["public.jpeg"], suggestedName: "icloud") { _, done in
      completion = done
      progress.cancellationHandler = { done(nil, NSError(domain: NSCocoaErrorDomain, code: NSUserCancelledError)) }
      return progress
    }
    let task = Task { try await provider.withFile(of: "public.jpeg") { _ in XCTFail("no bytes") } }
    try await Task.sleep(nanoseconds: 50_000_000)
    task.cancel()
    do {
      try await task.value
      XCTFail("must end")
    } catch {
      XCTAssertEqual(error as? ChunkedCopier.Failure, .cancelled, "not 'could not read'")
    }
    XCTAssertTrue(progress.isCancelled)
    completion?(nil, NSError(domain: "late", code: 1))  // a late second callback must not resume twice
  }

  func test_a_load_that_never_calls_back_after_cancel_still_ends() async throws {
    let provider = SystemProvider(typeIdentifiers: ["public.jpeg"], suggestedName: "x") { _, _ in nil }
    let task = Task { try await provider.withFile(of: "public.jpeg") { _ in } }
    try await Task.sleep(nanoseconds: 30_000_000)
    task.cancel()
    do { try await task.value; XCTFail() } catch {
      XCTAssertEqual(error as? ChunkedCopier.Failure, .cancelled)
    }
  }

  func test_a_cancelled_load_is_a_cancelled_copy_and_leaves_nothing() async throws {
    let provider = SystemProvider(typeIdentifiers: ["public.jpeg"], suggestedName: "x") { _, done in
      let progress = Progress(totalUnitCount: 1)
      progress.cancellationHandler = { done(nil, NSError(domain: NSCocoaErrorDomain, code: 3072)) }
      return progress
    }
    let s = stager()
    let task = Task { try await s.stage(plan([provider])) }
    try await Task.sleep(nanoseconds: 50_000_000)
    task.cancel()
    do { _ = try await task.value; XCTFail() } catch {
      XCTAssertEqual(error as? ChunkedCopier.Failure, .cancelled)
    }
    let pending = try? FileManager.default.contentsOfDirectory(
      atPath: group.appendingPathComponent("share-inbox/pending").path)
    XCTAssertEqual(pending ?? [], [])
  }

  func test_a_full_disk_is_named_as_no_space_not_as_unreadable() async throws {
    let full = StubProvider(name: "full")
    full.failure = ChunkedCopier.Failure.noSpace
    let batch = try await stager().stage(plan([full, StubProvider(name: "fits")]))
    XCTAssertEqual(batch.leftOut.noSpace, ["full.jpeg"])
    XCTAssertEqual(batch.leftOut.couldNotRead, [])
    XCTAssertEqual(batch.files.count, 1)
  }

  func test_another_write_failure_does_not_blame_the_photo() async throws {
    let bad = StubProvider(name: "bad")
    bad.failure = ChunkedCopier.Failure.cannotWrite
    let batch = try await stager().stage(plan([bad]))
    XCTAssertEqual(batch.leftOut.couldNotStore, ["bad.jpeg"])
    XCTAssertEqual(batch.leftOut.couldNotRead, [])
  }

  func test_write_errors_are_classified() {
    XCTAssertEqual(
      ChunkedCopier.classify(NSError(domain: NSPOSIXErrorDomain, code: Int(ENOSPC))), .noSpace)
    XCTAssertEqual(
      ChunkedCopier.classify(NSError(domain: NSCocoaErrorDomain, code: NSFileWriteOutOfSpaceError)),
      .noSpace)
    XCTAssertEqual(
      ChunkedCopier.classify(NSError(domain: NSPOSIXErrorDomain, code: Int(EIO))), .cannotWrite)
  }

  func test_what_already_waits_in_the_inbox_counts_against_the_total() async throws {
    var s = stager()
    s.totalCap = 10_000
    s.inboxBytes = { _, _ in 9_000 }
    let batch = try await s.stage(plan([StubProvider(name: "a", bytes: 2_000)]))
    XCTAssertEqual(batch.files.count, 0)
    XCTAssertEqual(batch.leftOut.overTotal, ["a.jpeg"])
    XCTAssertEqual(try regularFiles(in: batch.directory).filter { $0.lastPathComponent == "i0" }.count, 0)
  }

  func test_the_total_holds_across_the_items_of_one_share() async throws {
    var s = stager()
    s.totalCap = 5_000
    s.inboxBytes = { _, _ in 0 }
    let batch = try await s.stage(
      plan([StubProvider(name: "a", bytes: 3_000), StubProvider(name: "b", bytes: 3_000)]))
    XCTAssertEqual(batch.files.map(\.displayName), ["a.jpeg"])
    XCTAssertEqual(batch.leftOut.overTotal, ["b.jpeg"])
  }

  func test_the_inbox_size_counts_pending_and_confirmed_files() throws {
    let a = group.appendingPathComponent("share-inbox/pending/x")
    try FileManager.default.createDirectory(at: a, withIntermediateDirectories: true)
    try Data(count: 1_000).write(to: a.appendingPathComponent("i0"))
    let b = group.appendingPathComponent("share-inbox/k1/k2/batch")
    try FileManager.default.createDirectory(at: b, withIntermediateDirectories: true)
    try Data(count: 500).write(to: b.appendingPathComponent("i0"))
    XCTAssertEqual(ShareStager.systemInboxBytes(group.appendingPathComponent("share-inbox"), excluding: nil), 1_500)
  }

  // MARK: a killed extension

  func test_a_copy_that_was_killed_is_removed_once_its_lease_is_old() throws {
    let stale = group.appendingPathComponent("share-inbox/pending/dead")
    try FileManager.default.createDirectory(at: stale, withIntermediateDirectories: true)
    try Data(String(Int64((noon.timeIntervalSince1970 - 120) * 1000)).utf8)
      .write(to: stale.appendingPathComponent("lease"))
    try Data([1]).write(to: stale.appendingPathComponent("i0"))
    stager().sweepStalePending()
    XCTAssertFalse(FileManager.default.fileExists(atPath: stale.path))
  }

  func test_a_copy_that_is_still_going_is_left_alone() throws {
    let live = group.appendingPathComponent("share-inbox/pending/live")
    try FileManager.default.createDirectory(at: live, withIntermediateDirectories: true)
    try Data(String(Int64((noon.timeIntervalSince1970 - 5) * 1000)).utf8)
      .write(to: live.appendingPathComponent("lease"))
    stager().sweepStalePending()
    XCTAssertTrue(FileManager.default.fileExists(atPath: live.path))
  }

  func test_a_killed_copy_never_leaves_a_confirmed_manifest() async throws {
    let held = HeldProvider()
    let s = stager()
    let task = Task { try await s.stage(ItemPlanner.plan([held])) }
    try await Task.sleep(nanoseconds: 60_000_000)
    let walker = FileManager.default.enumerator(at: group.appendingPathComponent("share-inbox"), includingPropertiesForKeys: nil)
    var names: [String] = []
    while let url = walker?.nextObject() as? URL { names.append(url.lastPathComponent) }
    XCTAssertFalse(names.contains("manifest.json"), "nothing a reader would take is there")
    XCTAssertTrue(names.contains("lease"), "only the lease says it exists")
    held.release()
    _ = try await task.value
  }

  func test_an_item_that_is_still_coming_from_the_cloud_keeps_its_lease() async throws {
    var clock = noon
    let ticks = TickGate()
    var s = stager(now: { clock })
    s.leaseSleep = { _ in await ticks.wait() }
    let held = HeldProvider()
    let task = Task { try await s.stage(ItemPlanner.plan([held])) }
    for _ in 0..<200 where !(await ticks.hasWaiter) { try await Task.sleep(nanoseconds: 5_000_000) }
    clock = clock.addingTimeInterval(120)
    await ticks.fire()
    try await Task.sleep(nanoseconds: 50_000_000)
    let batchDirectory = try XCTUnwrap(
      try FileManager.default.contentsOfDirectory(atPath: group.appendingPathComponent("share-inbox/pending").path).first)
    let lease = try String(
      contentsOf: group.appendingPathComponent("share-inbox/pending/\(batchDirectory)/lease"), encoding: .utf8)
    XCTAssertEqual(Double(lease), clock.timeIntervalSince1970 * 1000, "renewed with nothing copying")
    held.release()
    _ = try await task.value
  }

  // MARK: review of the staging core

  func test_a_second_commit_for_the_same_batch_leaves_the_confirmed_batch_intact() async throws {
    let s = stager()
    let batch = try await s.stage(plan([StubProvider(), StubProvider(name: "two")]))
    let first = try s.commit(
      batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
      reread: { usable() })
    let before = try confirmedManifests(in: group)
    XCTAssertEqual(before.count, 1)
    let filesBefore = try regularFiles(in: group).map(\.path).sorted()

    XCTAssertThrowsError(
      try s.commit(
        batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
        reread: { usable() })
    ) { XCTAssertEqual($0 as? CommitFailure, .alreadyEnded) }

    XCTAssertEqual(try confirmedManifests(in: group).count, 1)
    XCTAssertEqual(try regularFiles(in: group).map(\.path).sorted(), filesBefore)
    XCTAssertEqual(first.phase, .confirmed)
  }

  func test_a_commit_after_a_discard_touches_nothing() async throws {
    let s = stager()
    let batch = try await s.stage(plan([StubProvider()]))
    s.discard(batch)
    XCTAssertThrowsError(
      try s.commit(
        batch, account: account(), generation: 4, choices: ConfirmedChoices(albumId: nil),
        reread: { usable() })
    ) { XCTAssertEqual($0 as? CommitFailure, .alreadyEnded) }
    XCTAssertEqual(try confirmedManifests(in: group).count, 0)
  }

  func test_a_cancel_during_the_copy_stops_it_at_the_next_piece() async throws {
    final class Box { var task: Task<PendingBatch, Error>? }
    let box = Box()
    var calls = 0
    let big = StubProvider(types: ["public.mpeg-4"], name: "clip", bytes: 16 << 20)
    let s = stager()
    box.task = Task {
      try await s.stage(self.plan([big])) { _, _ in
        calls += 1
        if calls == 1 { box.task?.cancel() }
        return true
      }
    }
    do { _ = try await box.task!.value; XCTFail("a cancelled copy must throw") } catch {
      XCTAssertEqual(error as? ChunkedCopier.Failure, .cancelled)
    }
    XCTAssertEqual(calls, 1, "no piece after the cancel reported progress")
    let pending = try? FileManager.default.contentsOfDirectory(
      atPath: group.appendingPathComponent("share-inbox/pending").path)
    XCTAssertEqual(pending ?? [], [])
  }

  func test_a_cancel_during_the_body_does_not_return_before_the_body_ended() async throws {
    let started = DispatchSemaphore(value: 0)
    let release = DispatchSemaphore(value: 0)
    let bodyEnded = CancelFlag()
    let returned = CancelFlag()
    let endedWhenReturned = CancelFlag()
    let provider = SystemProvider(typeIdentifiers: ["public.jpeg"], suggestedName: "x") { _, done in
      DispatchQueue.global().async { done(URL(fileURLWithPath: "/dev/null"), nil) }
      return Progress(totalUnitCount: 1)
    }
    let task = Task {
      do {
        try await provider.withFile(of: "public.jpeg") { _ in
          started.signal()
          release.wait()
          bodyEnded.set()
        }
      } catch {}
      if bodyEnded.isSet { endedWhenReturned.set() }
      returned.set()
    }
    await withCheckedContinuation { continuation in
      DispatchQueue.global().async {
        started.wait()
        continuation.resume()
      }
    }
    task.cancel()
    try await Task.sleep(nanoseconds: 150_000_000)
    XCTAssertFalse(returned.isSet, "the caller must wait for a body that is running")
    release.signal()
    await task.value
    XCTAssertTrue(endedWhenReturned.isSet)
  }

  func test_the_inbox_is_read_again_before_every_item() async throws {
    var s = stager()
    s.totalCap = 10_000
    var reads = 0
    // Another process fills the inbox while this share copies its first item.
    s.inboxBytes = { _, _ in
      reads += 1
      return reads == 1 ? 0 : 9_000
    }
    let batch = try await s.stage(
      plan([StubProvider(name: "a", bytes: 500), StubProvider(name: "b", bytes: 2_000)]))
    XCTAssertEqual(batch.files.map(\.displayName), ["a.jpeg"])
    XCTAssertEqual(batch.leftOut.overTotal, ["b.jpeg"])
    XCTAssertEqual(reads, 2)
  }

  func test_the_inbox_size_leaves_out_this_shares_own_copies() throws {
    let own = group.appendingPathComponent("share-inbox/pending/mine")
    try FileManager.default.createDirectory(at: own, withIntermediateDirectories: true)
    try Data(count: 700).write(to: own.appendingPathComponent("i0"))
    let other = group.appendingPathComponent("share-inbox/pending/theirs")
    try FileManager.default.createDirectory(at: other, withIntermediateDirectories: true)
    try Data(count: 300).write(to: other.appendingPathComponent("i0"))
    XCTAssertEqual(
      ShareStager.systemInboxBytes(group.appendingPathComponent("share-inbox"), excluding: own), 300)
  }

  func test_a_source_that_opens_and_then_fails_to_read_is_unreadable_not_unwritable() throws {
    // A directory opens for reading and fails at the first read (EISDIR).
    let source = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try FileManager.default.createDirectory(at: source, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: source) }
    let target = group.appendingPathComponent("out")
    XCTAssertThrowsError(try ChunkedCopier().copy(from: source, to: target)) {
      XCTAssertEqual($0 as? ChunkedCopier.Failure, .cannotRead)
    }
    XCTAssertFalse(FileManager.default.fileExists(atPath: target.path), "no partial file")
  }

  func test_a_destination_that_cannot_be_created_is_unwritable_and_leaves_nothing() throws {
    let source = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    try Data(count: 10).write(to: source)
    defer { try? FileManager.default.removeItem(at: source) }
    let target = group.appendingPathComponent("missing/dir/out")
    XCTAssertThrowsError(try ChunkedCopier().copy(from: source, to: target)) {
      XCTAssertEqual($0 as? ChunkedCopier.Failure, .cannotWrite)
    }
  }

  func test_a_full_disk_at_creation_is_named_as_no_space() {
    XCTAssertEqual(
      ChunkedCopier.classify(NSError(domain: NSPOSIXErrorDomain, code: Int(ENOSPC))), .noSpace)
  }

}

/// Holds the lease timer of a stager until a test lets it tick.
actor TickGate {
  private var waiters: [CheckedContinuation<Void, Never>] = []
  var hasWaiter: Bool { !waiters.isEmpty }
  func wait() async { await withCheckedContinuation { waiters.append($0) } }
  func fire() {
    let now = waiters
    waiters = []
    now.forEach { $0.resume() }
  }
}
