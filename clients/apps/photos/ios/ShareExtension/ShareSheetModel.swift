import Foundation

/// Tells a copy running off the main thread to stop.
final class CopyStop {
  private let lock = NSLock()
  private var stopped = false
  var isStopped: Bool {
    lock.lock()
    defer { lock.unlock() }
    return stopped
  }
  func stop() {
    lock.lock()
    stopped = true
    lock.unlock()
  }
}

/// What the sheet is in front of the person, and why it stopped when it did.
enum ShareScreen: Equatable {
  /// The snapshot is being read.
  case checking
  /// The share cannot go on; the only way out is Close.
  case blocked(Blocked)
  /// The sheet: what is shared, where it goes, Cancel and Add.
  case sheet
  /// The list of albums to choose from.
  case albums
  /// Confirmed. The app has to be opened to upload.
  case saved

  enum Blocked: Equatable {
    case signIn
    case openAppOnce
    case nothingToAdd
    case accountsChanged
    case cannotSave
  }
}

/// The state of the Share sheet and what each tap does. It reads the snapshot before it looks at a
/// shared item, copies the items while the person decides, and confirms only on Add (design D8, D12,
/// D14). It knows nothing of SwiftUI or of the extension context, so it can be tested whole.
@MainActor
final class ShareSheetModel: ObservableObject {
  @Published private(set) var screen: ShareScreen = .checking
  @Published private(set) var accounts: [SnapshotAccount] = []
  @Published private(set) var account: SnapshotAccount? { didSet { speak() } }
  /// The language of the words; the view is rebuilt when it changes.
  @Published private(set) var form = ShareForm.english
  @Published private(set) var album: SnapshotAccount.Album?
  @Published private(set) var leftOut = LeftOut()
  @Published private(set) var photos = 0
  @Published private(set) var videos = 0
  /// Items copied so far and items to copy.
  @Published private(set) var copied = 0
  @Published private(set) var toCopy = 0
  @Published private(set) var copyDone = false
  /// The first staged items, for the strip of small pictures: nil where one cannot be shown.
  @Published private(set) var pictures: [URL?] = []
  @Published private(set) var totalBytes: Int64 = 0
  /// Add was tapped before the copy ended; the share is confirmed as soon as it does.
  @Published private(set) var adding = false

  private let intake: ShareIntake
  private let stager: ShareStager?
  private let providers: [SharedProvider]
  private let finish: (_ completed: Bool) -> Void
  private let voiceOverRunning: () -> Bool
  private let announce: (String) -> Void
  private let closeAfter: TimeInterval
  private let sleep: (TimeInterval) async -> Void
  private let leaseSleep: (TimeInterval) async -> Void
  private let preferred: [String]

  private var snapshot: UsableSnapshot?
  private var plan = ItemPlanner.Plan()
  private var batch: PendingBatch?
  private let stop = CopyStop()
  private var copyTask: Task<Void, Never>?
  private var leaseTask: Task<Void, Never>?
  /// What was on screen when Add was tapped.
  private var notesWhenAdded: Set<String> = []
  /// Something was left out only after Add: the last screen must be read, not left to close.
  @Published private(set) var holdsLastScreen = false
  private var finished = false

  /// - Parameters:
  ///   - finish: ends the extension's request; `true` after a share was confirmed.
  ///   - closeAfter: how long the last screen stays when nobody uses VoiceOver.
  init(
    intake: ShareIntake, stager: ShareStager?, providers: [SharedProvider],
    finish: @escaping (Bool) -> Void, voiceOverRunning: @escaping () -> Bool = { false },
    announce: @escaping (String) -> Void = { _ in }, closeAfter: TimeInterval = 2.5,
    sleep: @escaping (TimeInterval) async -> Void = ShareStager.systemSleep,
    leaseSleep: @escaping (TimeInterval) async -> Void = ShareStager.systemSleep,
    preferred: [String] = Locale.preferredLanguages
  ) {
    self.intake = intake
    self.stager = stager
    self.providers = providers
    self.finish = finish
    self.voiceOverRunning = voiceOverRunning
    self.announce = announce
    self.closeAfter = closeAfter
    self.sleep = sleep
    self.leaseSleep = leaseSleep
    self.preferred = preferred
    speak()
  }

  private func speak() {
    form = ShareForm.of(tag: account?.language, preferred: preferred)
    ShareStrings.form = form
  }

  // MARK: what the sheet shows

  var countsText: String { ShareStrings.counts(photos: photos, videos: videos) }

  /// The counts, with the total size once the copy is done.
  var summaryText: String {
    guard copyDone else { return countsText }
    return "\(countsText), \(ShareStrings.size(totalBytes))"
  }

  /// The first line of the last screen, for what was really staged.
  var savedText: String { ShareStrings.notUploaded(countsText, total: photos + videos) }

  /// Several accounts whose labels read the same cannot be told apart by the person.
  var needsAccountChoice: Bool { account == nil && !accounts.isEmpty }

  /// Add is possible once there is an account and something that can still be added.
  var canAdd: Bool {
    guard screen == .sheet, !adding, account != nil else { return false }
    return !copyDone || !(batch?.files.isEmpty ?? true)
  }

  /// The sheet must not be swiped away while the share is being confirmed.
  var locksDismissal: Bool { adding }

  /// The notes about what was left out, in the order the person needs them.
  var notes: [String] {
    var lines: [String] = []
    if !leftOut.notMedia.isEmpty { lines.append(ShareStrings.notMedia(leftOut.notMedia)) }
    if !leftOut.couldNotRead.isEmpty { lines.append(ShareStrings.couldNotRead(leftOut.couldNotRead)) }
    if leftOut.overCap > 0 { lines.append(ShareStrings.overCap(leftOut.overCap)) }
    if !leftOut.noSpace.isEmpty { lines.append(ShareStrings.noSpace(leftOut.noSpace)) }
    if !leftOut.overTotal.isEmpty { lines.append(ShareStrings.overTotal(leftOut.overTotal)) }
    if !leftOut.couldNotStore.isEmpty { lines.append(ShareStrings.couldNotStore(leftOut.couldNotStore)) }
    return lines
  }

  /// "Preparing 2 of 5…" while the copy runs and Add has not been tapped.
  var preparingText: String? {
    guard screen == .sheet, !copyDone, !adding, toCopy > 0 else { return nil }
    return ShareStrings.preparing(min(copied, toCopy - 1), of: toCopy)
  }

  // MARK: steps

  func start() async {
    guard screen == .checking else { return }
    switch await intake.begin(providers: providers) {
    case .refused(let reason):
      screen = .blocked(reason == .noAccount ? .signIn : .openAppOnce)
    case .ready(let usable, let planned):
      snapshot = usable
      accounts = usable.accounts
      account = initialAccount(usable)
      plan = planned
      photos = planned.items.filter { $0.kind == .photo }.count
      videos = planned.items.count - photos
      toCopy = planned.items.count
      leftOut = LeftOut(notMedia: planned.notMedia, overCap: planned.overCap)
      if planned.items.isEmpty {
        screen = .blocked(.nothingToAdd)
      } else if let stager {
        screen = .sheet
        stager.sweepStalePending()
        copyTask = Task { await self.copy(with: stager) }
      } else {
        screen = .blocked(.cannotSave)
      }
    }
    await copyTask?.value
  }

  func chooseAccount(_ chosen: SnapshotAccount) {
    guard chosen != account else { return }
    account = chosen
    album = nil
  }

  func showAlbums() { if screen == .sheet { screen = .albums } }

  func chooseAlbum(_ chosen: SnapshotAccount.Album?) {
    guard screen == .albums else { return }
    album = chosen
    screen = .sheet
  }

  func backToSheet() { if screen == .albums { screen = .sheet } }

  /// Add. Confirms at once when the copy is done, else as soon as it is.
  func add() {
    guard canAdd else { return }
    notesWhenAdded = Set(notes)
    if let batch, copyDone {
      confirm(batch)
    } else {
      adding = true
    }
  }

  /// Cancel, a swipe down before Add, or the sheet going away: the copies are deleted.
  func cancel() {
    guard !finished else { return }
    if screen == .saved {
      end(completed: true)
      return
    }
    stop.stop()
    copyTask?.cancel()
    leaseTask?.cancel()
    if let batch { stager?.discard(batch) }
    end(completed: false)
  }

  /// Close on a screen that only says why nothing can be added.
  func close() { cancel() }

  /// Done on the last screen.
  func done() {
    guard screen == .saved else { return }
    end(completed: true)
  }

  // MARK: private

  private func initialAccount(_ usable: UsableSnapshot) -> SnapshotAccount? {
    if usable.accounts.count == 1 { return usable.accounts[0] }
    guard let active = usable.active,
      let current = usable.accounts.first(where: { $0.server == active.server && $0.account == active.account }),
      usable.accounts.filter({ $0.label == current.label }).count == 1
    else { return nil }
    return current
  }

  private func copy(with stager: ShareStager) async {
    do {
      let stop = self.stop
      let made = try await stager.stage(plan) { [weak self] done, _ in
        Task { @MainActor in self?.copied = done }
        return !stop.isStopped
      }
      guard !finished else {
        stager.discard(made)
        return
      }
      batch = made
      leftOut = made.leftOut
      copied = toCopy
      copyDone = true
      // What was really staged is what the person is told about from here on.
      let videosStaged = made.files.filter { $0.mediaType.hasPrefix("video/") }.count
      videos = videosStaged
      photos = made.files.count - videosStaged
      totalBytes = made.files.reduce(0) { $0 + $1.size }
      pictures = made.files.map {
        $0.mediaType.hasPrefix("image/") ? made.directory.appendingPathComponent($0.id) : nil
      }
      keepLease(of: made, with: stager)
      if made.files.isEmpty {
        adding = false
      } else if adding {
        confirm(made)
      }
    } catch {
      if !finished {
        adding = false
        screen = .blocked(.cannotSave)
      }
    }
  }

  private func confirm(_ batch: PendingBatch) {
    guard let stager, let account, let snapshot else { return }
    let choices = ConfirmedChoices(albumId: album?.id)
    do {
      _ = try stager.commit(
        batch, account: account, generation: snapshot.generation, choices: choices, reread: intake.reread)
      adding = false
      leaseTask?.cancel()
      holdsLastScreen = !Set(notes).subtracting(notesWhenAdded).isEmpty
      screen = .saved
      afterSaved()
    } catch CommitFailure.snapshotChanged {
      adding = false
      screen = .blocked(.accountsChanged)
    } catch CommitFailure.nothingStaged {
      adding = false
      screen = .blocked(.nothingToAdd)
    } catch {
      adding = false
      screen = .blocked(.cannotSave)
    }
  }

  /// The last screen closes by itself, unless someone is listening to it: then it is announced and
  /// stays until Done.
  private func afterSaved() {
    if voiceOverRunning() {
      announce(([savedText] + notes).joined(separator: " "))
      return
    }
    if holdsLastScreen { return }
    Task { @MainActor in
      await sleep(closeAfter)
      if screen == .saved { done() }
    }
  }

  /// Renews the pending batch's lease for as long as the sheet is open, so that no other share's
  /// sweep takes the copies away while the person decides.
  private func keepLease(of batch: PendingBatch, with stager: ShareStager) {
    leaseTask = Task { @MainActor in
      while !Task.isCancelled {
        await leaseSleep(ShareStager.leaseEvery)
        if !Task.isCancelled { stager.renewLease(of: batch) }
      }
    }
  }

  private func end(completed: Bool) {
    leaseTask?.cancel()
    guard !finished else { return }
    finished = true
    finish(completed)
  }
}
