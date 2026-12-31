import Flutter
import Foundation
import Testing

@testable import Runner

struct BackgroundUploadServiceTests {
  private func root() -> URL {
    FileManager.default.temporaryDirectory.appendingPathComponent("uploads-\(UUID().uuidString)")
  }

  private func account() -> String { "account-\(UUID().uuidString)" }

  private func name(_ account: String, _ policy: BackgroundTransferPolicy = .wifiOnly) -> UploadSessionName {
    UploadSessionName(accountKey: account, policy: policy)
  }

  private let cellular = BackgroundTransferPolicy(
    allowsCellular: true, allowsExpensive: true, allowsConstrained: false)

  /// Writes a chunk file into the session's journal and returns the chunk for it.
  private func chunk(
    _ service: BackgroundUploadService, _ name: UploadSessionName, item: String = "item-1",
    bytes: Int = 1024, url: URL = URL(string: "http://127.0.0.1:9/uploads/1")!
  ) throws -> BackgroundChunk {
    let file = "chunk-\(UUID().uuidString)"
    try Data(repeating: 7, count: bytes).write(to: service.chunksDirectory(name).appendingPathComponent(file))
    return BackgroundChunk(
      id: UUID().uuidString, itemKey: item, file: file, url: url, offset: 0, length: Int64(bytes),
      headers: ["Upload-Offset": "0", "Upload-Complete": "?0", "Content-Type": "application/partial-upload"])
  }

  /// A chunk that is only in the journal: no task, so nothing can run or be sent.
  private func recorded(
    _ service: BackgroundUploadService, _ name: UploadSessionName, item: String = "item-1", bytes: Int = 1024
  ) throws -> BackgroundChunk {
    let made = try chunk(service, name, item: item, bytes: bytes)
    try service.uploader(name).journal.record(made)
    return made
  }

  // MARK: names

  @Test func aSessionNameRoundTripsAndCarriesThePolicy() throws {
    let wifi = name("a b/c.d")
    #expect(wifi.identifier.hasPrefix("dev.stube.photos.upload."))
    #expect(wifi.identifier.hasSuffix(".w"))
    #expect(!wifi.account.contains("."), "the account part is one file-safe word")
    #expect(UploadSessionName(identifier: wifi.identifier) == wifi)

    let mobile = name("a b/c.d", cellular)
    #expect(mobile.identifier != wifi.identifier, "another policy is another session")
    #expect(UploadSessionName(identifier: mobile.identifier)?.policy == cellular)
  }

  @Test func aNameThatIsNotOursOrNotWellFormedIsRefused() {
    #expect(UploadSessionName(identifier: "com.other.session") == nil)
    #expect(UploadSessionName(identifier: "dev.stube.photos.upload.acct.zz") == nil)
    #expect(UploadSessionName(identifier: "dev.stube.photos.upload.acct.cc") == nil, "a letter once")
    #expect(UploadSessionName(identifier: "dev.stube.photos.upload..w") == nil)
    #expect(UploadSessionName(identifier: "dev.stube.photos.upload.w") == nil)
  }

  // MARK: limits and the folders

  @Test func chunksAreHandedOverUpToTheLimitsOfTheAccountAcrossSessions() async throws {
    let service = BackgroundUploadService(
      root: root(), limits: BackgroundUploadLimits(maxChunks: 2, maxBytes: 3000))
    let id = account()
    defer { service.purge(account: id) }
    let one = try chunk(service, name(id), item: "a", bytes: 1000)
    let two = try chunk(service, name(id, cellular), item: "b", bytes: 1000)
    let three = try chunk(service, name(id), item: "c", bytes: 1000)

    try service.submit(name(id), chunk: one, authorization: "Bearer t")
    try service.submit(name(id, cellular), chunk: two, authorization: "Bearer t")
    #expect(throws: BackgroundUploadError.busy) {
      try service.submit(name(id), chunk: three, authorization: "Bearer t")
    }

    let bytes = BackgroundUploadService(
      root: root(), limits: BackgroundUploadLimits(maxChunks: 10, maxBytes: 1500))
    defer { bytes.purge(account: id) }
    try bytes.submit(name(id), chunk: try chunk(bytes, name(id), bytes: 1000), authorization: "Bearer t")
    #expect(throws: BackgroundUploadError.busy) {
      try bytes.submit(name(id), chunk: try chunk(bytes, name(id), item: "z", bytes: 1000), authorization: "Bearer t")
    }
  }

  @Test func aChunkWhoseFileIsNotInTheJournalIsInvalid() throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let missing = BackgroundChunk(
      id: "x", itemKey: "i", file: "nope", url: URL(string: "http://127.0.0.1:9/")!, offset: 0,
      length: 1, headers: [:])
    #expect(throws: BackgroundUploadError.invalid) {
      try service.submit(name(id), chunk: missing, authorization: "Bearer t")
    }
  }

  @Test func theListShowsEverySessionOfTheAccountAndNothingOfAnother() async throws {
    let service = BackgroundUploadService(root: root())
    let mine = account()
    let other = account()
    defer {
      service.purge(account: mine)
      service.purge(account: other)
    }
    let wifi = try recorded(service, name(mine))
    let mobile = try recorded(service, name(mine, cellular))
    _ = try recorded(service, name(other))

    let listed = await service.list(account: mine)
    #expect(Set(listed.map(\.chunk.id)) == [wifi.id, mobile.id])
    #expect(Set(listed.map(\.session)).count == 2)
    #expect(listed.allSatisfy { !$0.running && $0.result == nil })
  }

  // MARK: a real session

  @Test func aChunkIsSentThroughTheSessionAndItsResultIsListed() async throws {
    let server = try LoopbackServer { request in
      let offset = Int64(request.headers["upload-offset"] ?? "") ?? 0
      return (204, ["Upload-Offset": "\(offset + Int64(request.body.count))"])
    }
    try await server.start()
    defer { server.stop() }
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let sent = try chunk(service, name(id), bytes: 2048, url: server.url)

    try service.submit(name(id), chunk: sent, authorization: "Bearer fresh")
    var state: BackgroundChunkState?
    // Up to 360 s: other tests' background transfers can go first, so on a loaded Mac this one may
    // start minutes late.
    for _ in 0..<7200 {
      state = await service.list(account: id).first { $0.chunk.id == sent.id && $0.result != nil }
      if state != nil { break }
      try await Task.sleep(nanoseconds: 50_000_000)
    }
    #expect(state?.result?.outcome == .accepted(offset: 2048))
    #expect(server.requests.first?.headers["authorization"] == "Bearer fresh")

    #expect(await service.acknowledge(session: name(id).identifier, id: sent.id))
    #expect(await service.list(account: id).isEmpty)
  }

  @Test func aChunkWhoseTaskRunsIsNotAcknowledgedAndNotDeletedFromUnderIt() async throws {
    let gate = DispatchSemaphore(value: 0)
    let server = try LoopbackServer { _ in
      _ = gate.wait(timeout: .now() + 30)  // a chunk the server is slow to answer
      return (204, [:])
    }
    try await server.start()
    defer {
      gate.signal()
      server.stop()
    }
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let sent = try chunk(service, name(id), item: "slow", bytes: 4096, url: server.url)
    try service.submit(name(id), chunk: sent, authorization: "Bearer t")
    for _ in 0..<100 where server.requests.isEmpty { try await Task.sleep(nanoseconds: 50_000_000) }
    let file = try service.uploader(name(id)).journal.chunkFileURL(sent.file)

    let dropped = await service.acknowledge(session: name(id).identifier, id: sent.id)

    #expect(!dropped, "the task still runs")
    #expect(FileManager.default.fileExists(atPath: file.path), "its file is still there")
    #expect(await service.list(account: id).map(\.chunk.id) == [sent.id])

    #expect(await service.quiesce(account: id, itemKey: "slow", timeout: 10))
    #expect(await service.acknowledge(session: name(id).identifier, id: sent.id), "idle now")
    #expect(await service.list(account: id).isEmpty)
  }

  @Test func quiesceStopsTheItemsTasksAndWaitsUntilTheyAreRecordedAsCancelled() async throws {
    let gate = DispatchSemaphore(value: 0)
    let server = try LoopbackServer { _ in
      _ = gate.wait(timeout: .now() + 30)  // a chunk the server is slow to answer
      return (204, [:])
    }
    try await server.start()
    defer {
      gate.signal()
      server.stop()
    }
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let sent = try chunk(service, name(id), item: "slow", bytes: 4096, url: server.url)
    try service.submit(name(id), chunk: sent, authorization: "Bearer t")
    for _ in 0..<100 where server.requests.isEmpty { try await Task.sleep(nanoseconds: 50_000_000) }

    let quiet = await service.quiesce(account: id, itemKey: "slow", timeout: 10)

    #expect(quiet, "no task of that item is left")
    let state = await service.list(account: id).first { $0.chunk.id == sent.id }
    #expect(state?.running == false)
    #expect(state?.result?.outcome == .cancelled)
  }

  @Test func stoppingEverythingWithDropLeavesNoChunkAndNoFile() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let one = try recorded(service, name(id))
    let two = try recorded(service, name(id, cellular))
    let files = [
      try service.uploader(name(id)).journal.chunkFileURL(one.file),
      try service.uploader(name(id, cellular)).journal.chunkFileURL(two.file),
    ]

    await service.stopAll(account: id, drop: true)

    #expect(await service.list(account: id).isEmpty)
    #expect(files.allSatisfy { !FileManager.default.fileExists(atPath: $0.path) })
  }

  @Test func stoppingWithoutDropKeepsTheChunksForTheNextRun() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let one = try recorded(service, name(id))
    await service.stopAll(account: id, drop: false)
    #expect(await service.list(account: id).map(\.chunk.id) == [one.id])
  }

  // MARK: a resubmit between the task list and the delete

  @Test func aChunkResubmittedBetweenTheTaskListAndTheDropIsNotDropped() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let idle = try recorded(service, name(id))
    let file = try service.uploader(name(id)).journal.chunkFileURL(idle.file)
    // The task list shows no task; before the drop is decided the scheduled run sends it again.
    service.afterTaskListForTests = {
      service.afterTaskListForTests = nil
      _ = service.resubmit(session: self.name(id).identifier, id: idle.id, authorization: "Bearer t")
    }

    let dropped = await service.acknowledge(session: name(id).identifier, id: idle.id)

    #expect(!dropped, "it is another attempt now")
    #expect(FileManager.default.fileExists(atPath: file.path), "its file is still there")
    #expect(await service.list(account: id).map(\.chunk.id) == [idle.id])
  }

  @Test func stoppingEverythingWithDropKeepsAChunkResubmittedSinceTheTaskList() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let idle = try recorded(service, name(id))
    let file = try service.uploader(name(id)).journal.chunkFileURL(idle.file)
    service.afterTaskListForTests = {
      service.afterTaskListForTests = nil
      _ = service.resubmit(session: self.name(id).identifier, id: idle.id, authorization: "Bearer t")
    }

    await service.stopAll(account: id, drop: true)

    #expect(FileManager.default.fileExists(atPath: file.path), "the new attempt's file is not deleted")
    #expect(await service.list(account: id).map(\.chunk.id) == [idle.id])
  }

  @Test func aChunkResubmittedBetweenTheTaskListAndTheMoveIsNotMoved() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let idle = try recorded(service, name(id))
    service.afterTaskListForTests = {
      service.afterTaskListForTests = nil
      _ = service.resubmit(session: self.name(id).identifier, id: idle.id, authorization: "Bearer t")
    }

    let moved = await service.move(id: idle.id, from: name(id).identifier, to: name(id, cellular))

    #expect(!moved)
    #expect(try service.uploader(name(id)).journal.chunk(idle.id) != nil, "it stays where its task is")
  }

  // MARK: a resubmit half done

  /// A resubmit of [id] that stops after its attempt is recorded and before its task starts; the
  /// returned function lets it finish.
  private func pausedResubmit(
    _ service: BackgroundUploadService, _ name: UploadSessionName, id: String
  ) throws -> () -> Void {
    let recorded = DispatchSemaphore(value: 0)
    let release = DispatchSemaphore(value: 0)
    try service.uploader(name).betweenRecordAndStartForTests = {
      recorded.signal()
      _ = release.wait(timeout: .now() + 20)
    }
    DispatchQueue.global().async {
      _ = service.resubmit(session: name.identifier, id: id, authorization: "Bearer t")
    }
    _ = recorded.wait(timeout: .now() + 10)
    return { release.signal() }
  }

  private func slowServer() async throws -> (LoopbackServer, DispatchSemaphore) {
    let gate = DispatchSemaphore(value: 0)
    let server = try LoopbackServer { _ in
      _ = gate.wait(timeout: .now() + 30)
      return (204, [:])
    }
    try await server.start()
    return (server, gate)
  }

  @Test func aDropThatLooksWhileAResubmitIsHalfDoneWaitsForItAndSeesItsTask() async throws {
    let (server, gate) = try await slowServer()
    defer {
      gate.signal()
      server.stop()
    }
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let idle = try chunk(service, name(id), item: "slow", url: server.url)
    try service.uploader(name(id)).journal.record(idle)
    let file = try service.uploader(name(id)).journal.chunkFileURL(idle.file)
    let release = try pausedResubmit(service, name(id), id: idle.id)

    async let dropped = service.acknowledge(session: name(id).identifier, id: idle.id)
    try await Task.sleep(nanoseconds: 300_000_000)
    release()

    let wasDropped = await dropped
    #expect(!wasDropped, "its task is there once the resubmit is done")
    #expect(FileManager.default.fileExists(atPath: file.path))
  }

  @Test func aStopAllDropThatLooksWhileAResubmitIsHalfDoneKeepsTheChunk() async throws {
    let (server, gate) = try await slowServer()
    defer {
      gate.signal()
      server.stop()
    }
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let idle = try chunk(service, name(id), item: "slow", url: server.url)
    try service.uploader(name(id)).journal.record(idle)
    let file = try service.uploader(name(id)).journal.chunkFileURL(idle.file)
    let release = try pausedResubmit(service, name(id), id: idle.id)

    async let stopped: Void = service.stopAll(account: id, drop: true, timeout: 1)
    try await Task.sleep(nanoseconds: 300_000_000)
    release()
    await stopped

    #expect(FileManager.default.fileExists(atPath: file.path), "the new attempt's file is not deleted")
  }

  @Test func aMoveThatLooksWhileAResubmitIsHalfDoneLeavesTheChunkWhereItsTaskIs() async throws {
    let (server, gate) = try await slowServer()
    defer {
      gate.signal()
      server.stop()
    }
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let idle = try chunk(service, name(id), item: "slow", url: server.url)
    try service.uploader(name(id)).journal.record(idle)
    let release = try pausedResubmit(service, name(id), id: idle.id)

    async let moved = service.move(id: idle.id, from: name(id).identifier, to: name(id, cellular))
    try await Task.sleep(nanoseconds: 300_000_000)
    release()

    let wasMoved = await moved
    #expect(!wasMoved)
    #expect(try service.uploader(name(id)).journal.chunk(idle.id) != nil)
  }

  // MARK: a policy change

  @Test func aChunkIsMovedToTheSessionOfTheNewPolicyAndNeverStaysInTheOldOne() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let held = try recorded(service, name(id, cellular))
    let oldFile = try service.uploader(name(id, cellular)).journal.chunkFileURL(held.file)

    let moved = await service.move(id: held.id, from: name(id, cellular).identifier, to: name(id))

    #expect(moved)
    #expect(!FileManager.default.fileExists(atPath: oldFile.path))
    let listed = await service.list(account: id)
    #expect(listed.map(\.chunk.id) == [held.id])
    #expect(listed.first?.session == name(id).identifier, "only the new policy's session has it")
    #expect(
      FileManager.default.fileExists(
        atPath: try service.uploader(name(id)).journal.chunkFileURL(held.file).path))
  }

  @Test func aMoveOfAnUnknownChunkOrToTheSameSessionOrAnotherAccountDoesNothing() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    let other = account()
    defer {
      service.purge(account: id)
      service.purge(account: other)
    }
    let held = try recorded(service, name(id))
    #expect(!(await service.move(id: "nope", from: name(id).identifier, to: name(id, cellular))))
    #expect(!(await service.move(id: held.id, from: name(id).identifier, to: name(id))))
    #expect(!(await service.move(id: held.id, from: name(id).identifier, to: name(other))))
    #expect(await service.list(account: id).map(\.chunk.id) == [held.id])
  }

  // MARK: the account goes

  @Test func purgingAnAccountDeletesItsJournalsAndFilesAndTouchesNoOtherAccount() async throws {
    let service = BackgroundUploadService(root: root())
    let gone = account()
    let stays = account()
    defer { service.purge(account: stays) }
    let first = try recorded(service, name(gone))
    _ = try recorded(service, name(gone, cellular))
    let kept = try recorded(service, name(stays))
    let file = try service.uploader(name(gone)).journal.chunkFileURL(first.file)

    service.purge(account: gone)

    #expect(service.sessions(account: gone).isEmpty)
    #expect(!FileManager.default.fileExists(atPath: file.path), "no copy of a photo stays")
    #expect(await service.list(account: stays).map(\.chunk.id) == [kept.id])
  }

  @Test func retainingAccountsPurgesTheOnesThatAreNoLongerSignedIn() async throws {
    let service = BackgroundUploadService(root: root())
    let signedIn = account()
    let signedOut = account()
    defer { service.purge(account: signedIn) }
    _ = try recorded(service, name(signedIn))
    let leftover = try recorded(service, name(signedOut))
    let file = try service.uploader(name(signedOut)).journal.chunkFileURL(leftover.file)

    // As after a restart: the app was killed during the sign-out and starts with no session objects.
    let fresh = BackgroundUploadService(root: service.rootForTests)
    fresh.retain(accounts: [signedIn])

    #expect(fresh.sessions(account: signedOut).isEmpty)
    #expect(!FileManager.default.fileExists(atPath: file.path))
    #expect(!fresh.sessions(account: signedIn).isEmpty)
  }

  // MARK: the wake

  @Test func aWakeForASessionWhoseFolderIsGoneCompletesAtOnceAndMakesNoTask() {
    let service = BackgroundUploadService(root: root())
    var completed = 0
    let wake = service.wake(identifier: name(account()).identifier) { completed += 1 }
    #expect(wake == nil)
    #expect(completed == 1)

    var other = 0
    #expect(service.wake(identifier: "com.other.session") { other += 1 } == nil)
    #expect(other == 1, "a name that is not ours is given back, never held")
  }

  @Test func aWakeForAKnownSessionIsHeldUntilItsEventsAndDartAreBothDone() throws {
    let service = BackgroundUploadService(root: root(), after: { _, _ in })
    let id = account()
    defer { service.purge(account: id) }
    let target = try service.uploader(name(id))
    var completed = 0
    let wake = try #require(service.wake(identifier: name(id).identifier) { completed += 1 })

    wake.setTaskCompleted(success: true)  // Dart is done
    #expect(completed == 0, "the session has not said its events are delivered")
    target.backgroundCompletion?()  // iOS: urlSessionDidFinishEvents
    #expect(completed == 1)
  }

  @Test func theGateCompletesAfterTheFallbackWhenTheEventsNeverCome() {
    var delayed: [() -> Void] = []
    var completed = 0
    let gate = WakeGate(after: { _, work in delayed.append(work) }) { completed += 1 }
    gate.dartDone()
    #expect(completed == 0)
    delayed.forEach { $0() }
    #expect(completed == 1)
    gate.eventsDelivered()
    gate.force()
    #expect(completed == 1, "once")
  }

  @Test func aWakeThatFailsIsGivenBackAtOnce() throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    _ = try service.uploader(name(id))
    var completed = 0
    let wake = try #require(service.wake(identifier: name(id).identifier) { completed += 1 })
    wake.setTaskCompleted(success: false)  // the deadline: iOS's handler must still be called
    #expect(completed == 1)
  }

  // MARK: the channel

  @Test func theChannelHandsOutTheChunkFolderTakesAChunkAndListsIt() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let messenger = FakeMessenger()
    BackgroundUploadChannel.register(messenger: messenger, service: service)
    let channel = BackgroundUploadChannel.name
    let policy: [String: Any] = ["cellular": false, "expensive": false, "constrained": false]

    let directory = try #require(
      messenger.call("directory", ["accountKey": id, "policy": policy], on: channel) as? String)
    try Data(count: 64).write(to: URL(fileURLWithPath: directory).appendingPathComponent("c1"))
    let wire: [String: Any] = [
      "id": "c1", "itemKey": "item", "file": "c1", "url": "http://127.0.0.1:9/u/1", "offset": 0,
      "length": 64, "headers": ["Upload-Offset": "0"],
    ]
    #expect(
      messenger.call(
        "submit", ["accountKey": id, "policy": policy, "chunk": wire, "authorization": "Bearer t"],
        on: channel) == nil)

    let listed = await messenger.callLater("list", ["accountKey": id], on: channel) as? [[String: Any]]
    #expect(listed?.first?["id"] as? String == "c1")
    #expect(listed?.first?["session"] as? String == name(id).identifier)
  }

  @Test func theChannelRefusesWhatItCannotUnderstandAndAnswersBusyAtTheLimit() async throws {
    let service = BackgroundUploadService(
      root: root(), limits: BackgroundUploadLimits(maxChunks: 0, maxBytes: 1))
    let id = account()
    defer { service.purge(account: id) }
    let messenger = FakeMessenger()
    BackgroundUploadChannel.register(messenger: messenger, service: service)
    let channel = BackgroundUploadChannel.name
    let policy: [String: Any] = ["cellular": false, "expensive": false, "constrained": false]

    #expect(messenger.call("directory", ["accountKey": id], on: channel) is FlutterError)
    #expect(messenger.call("submit", ["accountKey": id, "policy": policy], on: channel) is FlutterError)
    let directory = try #require(
      messenger.call("directory", ["accountKey": id, "policy": policy], on: channel) as? String)
    try Data(count: 64).write(to: URL(fileURLWithPath: directory).appendingPathComponent("c1"))
    let wire: [String: Any] = [
      "id": "c1", "itemKey": "item", "file": "c1", "url": "http://127.0.0.1:9/u/1", "offset": 0, "length": 64,
    ]
    let busy =
      messenger.call(
        "submit", ["accountKey": id, "policy": policy, "chunk": wire, "authorization": "Bearer t"],
        on: channel) as? FlutterError
    #expect(busy?.code == "busy")
  }

  // MARK: keys as Dart really makes them

  private let realKey = "https://home.example.org:8443/|0198e5c0-aaaa-7bbb-8ccc-123456789abc|household/with slash"

  @Test func theLimitsHoldForAnAccountKeyWithSlashesAndBars() throws {
    let service = BackgroundUploadService(
      root: root(), limits: BackgroundUploadLimits(maxChunks: 1, maxBytes: 1 << 20))
    defer { service.purge(account: realKey) }
    let one = try chunk(service, name(realKey), item: "a")
    let two = try chunk(service, name(realKey, cellular), item: "b")
    try service.submit(name(realKey), chunk: one, authorization: "Bearer t")
    #expect(throws: BackgroundUploadError.busy) {
      try service.submit(name(realKey, cellular), chunk: two, authorization: "Bearer t")
    }
    #expect(service.sessions(account: realKey).count == 2, "both sessions are found by the raw key")
  }

  @Test func aVeryLongKeyIsHashedSoTheFolderNameStaysShort() throws {
    let long = String(repeating: "https://home.example.org/|x/", count: 40)
    let session = name(long, cellular)
    #expect(session.identifier.utf8.count < 128)
    #expect(session.account.hasPrefix("~"), "a hash, which no file-safe form starts with")
    #expect(UploadSessionName(identifier: session.identifier) == session)
    #expect(name(long).account == name(long, cellular).account)
    #expect(name(long + "y").account != name(long).account)

    let service = BackgroundUploadService(root: root())
    defer { service.purge(account: long) }
    _ = try recorded(service, session)
    #expect(service.sessions(account: long) == [session])
  }

  // MARK: files nobody owns

  @Test func aFileThatNoJournalEntryNamesIsSweptOnceItIsOldEnoughAndNeverBefore() throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let kept = try recorded(service, name(id))
    let directory = try service.chunksDirectory(name(id))
    let stale = directory.appendingPathComponent("orphan-old")
    let fresh = directory.appendingPathComponent("orphan-new")
    try Data(count: 10).write(to: stale)
    try Data(count: 10).write(to: fresh)
    try FileManager.default.setAttributes(
      [.modificationDate: Date().addingTimeInterval(-3600)], ofItemAtPath: stale.path)

    service.sweepOrphans(minAge: 600)

    #expect(!FileManager.default.fileExists(atPath: stale.path))
    #expect(FileManager.default.fileExists(atPath: fresh.path), "it may be being written")
    #expect(
      FileManager.default.fileExists(atPath: directory.appendingPathComponent(kept.file).path),
      "a file a journal entry names stays")
  }

  @Test func aChunkRefusedAsBusyHasItsFileDeleted() throws {
    let service = BackgroundUploadService(
      root: root(), limits: BackgroundUploadLimits(maxChunks: 0, maxBytes: 1))
    let id = account()
    defer { service.purge(account: id) }
    let refused = try chunk(service, name(id))
    let file = try service.uploader(name(id)).journal.chunkFileURL(refused.file)
    #expect(throws: BackgroundUploadError.busy) {
      try service.submit(name(id), chunk: refused, authorization: "Bearer t")
    }
    #expect(!FileManager.default.fileExists(atPath: file.path))
  }

  // MARK: what Dart reads

  @Test func aChunkIsListedWithItsAddressAndWhenItsResultCame() throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let made = try recorded(service, name(id))
    let finished = Date(timeIntervalSince1970: 1_700_000_000.5)
    let state = BackgroundChunkState(
      session: name(id).identifier, chunk: made, running: false,
      result: BackgroundResult(
        id: made.id, itemKey: made.itemKey, outcome: .retryLater(status: 503, retryAfter: 30),
        finishedAt: finished))

    let wire = state.wire

    #expect(wire["url"] as? String == made.url.absoluteString)
    #expect(wire["finishedAt"] as? Int64 == 1_700_000_000_500)
  }

  // MARK: threads and the wake

  @Test func theChannelAnswersALaterResultOnTheMainThread() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let messenger = FakeMessenger()
    BackgroundUploadChannel.register(messenger: messenger, service: service)
    _ = await messenger.callLater("list", ["accountKey": id], on: BackgroundUploadChannel.name)
    #expect(messenger.lastReplyWasOnMain)
    _ = await messenger.callLater(
      "stopAll", ["accountKey": id, "drop": true], on: BackgroundUploadChannel.name)
    #expect(messenger.lastReplyWasOnMain)
  }

  @Test func eventsThatCameBeforeTheHandlerWasSetAreNotLost() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let target = try service.uploader(name(id))
    target.eventsDelivered()  // iOS was quicker than the wake hook

    await withCheckedContinuation { (continuation: CheckedContinuation<Void, Never>) in
      target.backgroundCompletion = { continuation.resume() }
    }
  }

  @Test func eventsNobodyWaitedForDoNotCountForTheNextChunk() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    defer { service.purge(account: id) }
    let target = try service.uploader(name(id))
    target.eventsDelivered()  // a delivery with no handler to take it
    try service.submit(name(id), chunk: chunk(service, name(id)), authorization: "Bearer t")

    var called = false
    target.backgroundCompletion = { called = true }
    try await Task.sleep(nanoseconds: 200_000_000)
    #expect(!called, "the new chunk has not delivered its events yet")
  }

  @Test func aSessionIsNotMadeAgainBeforeTheOldOneHasSaidItIsInvalid() async throws {
    let service = BackgroundUploadService(root: root())
    let id = account()
    let first = try service.uploader(name(id))

    service.purge(account: id)
    #expect(throws: BackgroundUploadError.busy) { _ = try service.uploader(name(id)) }

    var second: BackgroundUploader?
    for _ in 0..<200 {
      second = try? service.uploader(name(id))
      if second != nil { break }
      try await Task.sleep(nanoseconds: 50_000_000)
    }
    #expect(second != nil, "the old session reported it is invalid")
    #expect(second !== first)
    service.purge(account: id)
  }
}
