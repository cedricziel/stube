import 'dart:async';
import 'dart:math' show min;

import 'package:flutter/foundation.dart';

import 'backup/backup_ledger.dart';
import 'backup/backup_problem.dart' show StorageScope;
import 'backup/backup_status_reader.dart';
import 'backup/library_items.dart';
import 'backup/media_store_content.dart' show OriginalWait;
import 'backup/run_progress.dart';
import 'device_word.dart';
import 'photos_backup_status.dart';
import 'photos_backup_status_screen.dart' show photosBackupListLimit;
import 'texts/backup_words.dart';

/// Reads one device's backup status from its ledger and carries out "Retry failed" (mobile-apps
/// 18.1b).
///
/// It belongs to one session: one [BackupLedger] (so one account on one server) and one device
/// of it. Signing out or switching accounts means [dispose] and a new controller on the new
/// ledger; whatever the old one still had in flight is dropped when it ends, so it cannot
/// change what the new session shows, and a retry asked after [dispose] writes nothing. The
/// controller never closes the ledger; its owner does.
///
/// It reports what the ledger holds and no more: there are no server counts here, nothing says a
/// run is going, and a ledger that has not seen a whole scan is [PhotosBackupPhase.unknown],
/// not up to date.
class PhotosBackupStatusController {
  /// A controller for [deviceId] on [ledger]. [listLimit] bounds both item lists; the counts
  /// are of everything. [describe] names an item for a list row; until the integration supplies
  /// real names the default is its kind and the day it was taken, because the ledger keeps no
  /// file name for an item that was not sent yet. [now] is the clock every wait and pause is
  /// measured against: one that has not ended by then is shown, one that has is not.
  PhotosBackupStatusController({
    required this._ledger,
    required this._deviceId,
    this.listLimit = photosBackupListLimit,
    this._describe,
    this._words = _english,
    this._now = DateTime.now,
    this._sentConfirming,
    this._includeVideos,
    this.readEvery = const Duration(seconds: 2),
  });

  final BackupLedger _ledger;
  final String _deviceId;
  final String Function(AssetRow row, [List<AssetRow>? parts])? _describe;

  /// The language of names and reasons, asked at each read.
  final BackupWords Function() _words;
  final DateTime Function() _now;
  final Future<int?> Function()? _sentConfirming;

  /// Whether the backup sends videos; asked at each read, as the settings can change it.
  final bool Function()? _includeVideos;

  /// How soon after an item of a run moved the ledger is read again.
  final Duration readEvery;

  /// How many rows each list holds at most.
  final int listLimit;

  final ValueNotifier<PhotosBackupStatus?> _status = ValueNotifier(null);
  var _retrying = false;
  var _retryError = false;
  var _disposed = false;

  // What the ledger said at the last read that was applied, and the newest run's last report.
  PhotosBackupStatus? _ledgerStatus;
  RunProgress? _run;
  PhotosBackupStartWait? _startWait;

  // The next read of the ledger while a run goes, what had moved when it was asked for, and how
  // long the last one took.
  Timer? _liveRead;
  (int, int, int, int, int)? _moved;
  var _lastRead = Duration.zero;

  // Reads are numbered when they start. One that ends after a newer one was applied is older
  // than what is shown, and one that started before the last run ended saw the ledger with the
  // run still going: both are dropped.
  var _reads = 0;
  var _appliedRead = 0;
  var _firstReadAfterRun = 0;

  // Whether a run has ended and the read that follows it has not been applied yet.
  var _awaitingRead = false;
  DateTime? _heldSince;

  /// The state to show; null until the first [refresh] ends.
  ValueListenable<PhotosBackupStatus?> get status => _status;

  /// Where the run of this session and device reports to. Hand it to the [ForegroundRun] of the
  /// same ledger and device (`observer:`) and the status shows the run as it goes: items and
  /// bytes done, unknown totals while the library is read, a wait, and how the run ended.
  ///
  /// A report recomposes what is already held at once. The lists and counts of what is not backed
  /// up are the ledger's, so while items move it is read again, at most every [readEvery] however
  /// many reports come; it is read once as a run begins to wait, and once more for the last
  /// report of a run. A
  /// report from an older run than the newest one seen, one after the last report of its run,
  /// and anything after [dispose] is dropped.
  RunObserver get runObserver => _onReport;

  /// Shows the wait of a press that has not become a run yet; null when there is none.
  void showStart(PhotosBackupStartWait? wait) {
    if (_disposed) return;
    _startWait = wait;
    _publish();
  }

  // Whether the library was read whole since the last run.
  bool _counted = false;

  /// Takes note that the whole library was read since the last run. If nothing waits any more,
  /// what that run said of items it could not read is over.
  Future<void> libraryCounted() async {
    if (_disposed) return;
    _counted = true;
    await refresh();
  }

  void _onReport(RunProgress report) {
    if (_disposed) return;
    _counted = false;
    final current = _run;
    if (current != null &&
        (report.runId < current.runId ||
            (report.runId == current.runId && current.isFinal))) {
      return;
    }
    final beginsToWait =
        _waits(report) && (current == null || !_waits(current));
    _run = report;
    if (!report.isFinal) {
      final moved = _movedBy(report);
      if (moved != _moved) {
        _moved = moved;
        _liveRead ??= Timer(_readPause, _readLive);
      }
    } else {
      _liveRead?.cancel();
      _liveRead = null;
      _moved = null;
      // Whatever the ledger said before the end, or is being read for now, predates it.
      _awaitingRead = true;
      _firstReadAfterRun = _reads + 1;
    }
    _publish();
    if (report.isFinal) {
      unawaited(refresh());
    } else if (beginsToWait) {
      unawaited(_read(keepOnFailure: true));
    }
  }

  static (int, int, int, int, int) _movedBy(RunProgress report) => (
    report.runId,
    report.itemsFound,
    report.itemsDone,
    report.itemsSkipped,
    report.itemsFailed,
  );

  static const _longestPause = Duration(seconds: 30);

  // The ledger is read where the screen is drawn, and a large one takes a while: the reads of a
  // run may take a fiftieth of the time at most.
  Duration get _readPause {
    final rest = _lastRead * 50;
    if (rest <= readEvery) return readEvery;
    // A read the phone slept through says nothing about the ledger.
    return rest < _longestPause ? rest : _longestPause;
  }

  Future<void> _readLive() async {
    final read = Stopwatch()..start();
    final before = _moved;
    await _read(keepOnFailure: true);
    _lastRead = read.elapsed;
    // Over meanwhile, or the next run has asked for its own read.
    if (_disposed || _moved == null || (_liveRead?.isActive ?? false)) return;
    // Something moved during the read: once more.
    _liveRead = _moved == before ? null : Timer(_readPause, _readLive);
  }

  static bool _waits(RunProgress run) => run.waitsFor != null;

  /// Reads the ledger again. A read that ends after [dispose], after a newer read was shown, or
  /// that began before the last run ended, is dropped.
  Future<void> refresh() => _read();

  // With [keepOnFailure] a read that fails leaves what is shown.
  Future<void> _read({bool keepOnFailure = false}) async {
    if (_disposed) return;
    final ticket = ++_reads;
    PhotosBackupStatus next;
    try {
      final videos = _includeVideos?.call() ?? true;
      final snapshot = await _ledger.readStatus(
        _deviceId,
        listLimit: listLimit,
        includeVideos: videos,
      );
      // A run of another process leaves only its stop reason behind.
      final last = await _ledger.lastOutcome(
        since: DateTime.fromMillisecondsSinceEpoch(0),
      );
      next = _statusOf(
        snapshot,
        await _sent(),
        videos,
        refused: last.stopReason == PhotosBackupHold.signInRefused.code,
      );
    } on Object {
      if (keepOnFailure) return;
      next = PhotosBackupStatus(phase: PhotosBackupPhase.unreadable);
    }
    if (_disposed || ticket < _appliedRead || ticket < _firstReadAfterRun) {
      return;
    }
    _appliedRead = ticket;
    _awaitingRead = false;
    if (!keepOnFailure) _retryError = false;
    _ledgerStatus = next;
    _publish();
  }

  /// Leaves the item of the row [id] out of the backup, or with [back] takes it in again.
  Future<void> leaveOut(String id, {bool back = false}) => _decide(id, (key) {
    return back
        ? _ledger.takeBack(key.deviceId, key.localId)
        : _ledger.leaveOut(key.deviceId, key.localId);
  });

  /// Has the next run send the original of the row [id] instead of its edit.
  Future<void> backUpOriginal(String id) => _decide(id, _ledger.chooseOriginal);

  Future<void> _decide(
    String id,
    Future<void> Function(AssetKey key) act,
  ) async {
    if (_disposed) return;
    final bar = id.lastIndexOf('|');
    try {
      await act(
        AssetKey(
          deviceId: _deviceId,
          localId: id.substring(0, bar),
          resource: id.substring(bar + 1),
        ),
      );
    } on Object {
      // The row stays as it is and can be pressed again.
    }
    await refresh();
  }

  /// Puts the failed items of this device back in the queue, once at a time, then reads again.
  /// A call while one is under way, or after [dispose], does nothing. If the ledger refuses,
  /// the status says so.
  Future<void> retryFailed() async {
    if (_disposed || _retrying || _status.value == null) return;
    _retrying = true;
    _retryError = false;
    _publish();
    var failed = false;
    try {
      await _ledger.retryFailed(
        _deviceId,
        includeVideos: _includeVideos?.call() ?? true,
      );
    } on Object {
      failed = true;
    }
    _retrying = false;
    if (_disposed) return;
    await refresh();
    if (failed && !_disposed) {
      _retryError = true;
      _publish();
    }
  }

  /// Ends the session: later results are dropped. Does not close the ledger.
  void dispose() {
    if (_disposed) return;
    _disposed = true;
    _liveRead?.cancel();
    _status.dispose();
  }

  void _publish() {
    final next = _compose();
    if (next != null) _status.value = next;
  }

  // The ledger's status, with the run laid over it: a run that is going is what the person
  // sees; one that ended says why it stopped. The ledger keeps lists and counts either way.
  PhotosBackupStatus? _compose() {
    final run = _run;
    var base = _ledgerStatus;
    final nothingOpen =
        _counted &&
        base != null &&
        base.failedCount == 0 &&
        base.waitingCount == 0;
    if (nothingOpen && base.phase == PhotosBackupPhase.unknown) {
      base = base.withRun(phase: PhotosBackupPhase.idle);
    }
    final start = _startWait;
    PhotosBackupStatus? composed;
    if (start != null && base != null) {
      composed = _starting(start, base);
    } else if (run == null) {
      composed = base;
    } else if (!run.isFinal) {
      composed = _live(
        run,
        base ?? PhotosBackupStatus(phase: PhotosBackupPhase.idle),
      );
    } else if (base == null || _awaitingRead && run.stopReason == null) {
      // Nothing that is true yet: what is shown stays until the read after the end says what is
      // left.
      return null;
    } else if (nothingOpen &&
        (run.stopReason == PhotosBackupHold.waitingForOriginal.code ||
            run.stopReason == PhotosBackupHold.waitingForLocation.code)) {
      composed = base;
    } else {
      composed = _ended(run, base);
    }
    if (composed == null) return null;
    final goesOn = start != null ? !start.ended : run != null && !run.isFinal;
    if (!goesOn) composed = _withoutPromises(composed);
    return _since(composed)
        .withRetryState(retrying: _retrying, error: _retryError);
  }

  // Since when the run this controller watched has been held; a later hold of the same wait
  // keeps the time, and a pause nobody watched begin has none.
  PhotosBackupStatus _since(PhotosBackupStatus status) {
    final held =
        status.phase == PhotosBackupPhase.waiting ||
        status.phase == PhotosBackupPhase.paused;
    if (!held || _run == null) {
      _heldSince = null;
      return status;
    }
    return status.withRun(
      phase: status.phase,
      progress: status.progress,
      hold: status.hold,
      holdEnded: status.holdEnded,
      lastRunError: status.lastRunError,
      heldSince: _heldSince ??= _now(),
    );
  }

  // With no run going nothing asks the server again by itself, so no row may say it does or
  // name a time for it.
  PhotosBackupStatus _withoutPromises(PhotosBackupStatus status) {
    PhotosBackupHold? without(PhotosBackupHold hold) => switch (hold) {
      PhotosBackupHold.serverBusy => PhotosBackupHold.stillWaiting,
      PhotosBackupHold.queued => PhotosBackupHold.notStarted,
      _ => null,
    };
    if (status.waiting.every((i) => without(i.hold) == null)) return status;
    return status.withRun(
      phase: status.phase,
      hold: status.hold,
      holdEnded: status.holdEnded,
      lastRunError: status.lastRunError,
      waiting: [
        for (final item in status.waiting)
          if (without(item.hold) case final hold?)
            PhotosBackupWaitingItem(id: item.id, name: item.name, hold: hold)
          else
            item,
      ],
    );
  }

  PhotosBackupStatus _starting(
    PhotosBackupStartWait start,
    PhotosBackupStatus base,
  ) {
    // Once the wait is over, what the ledger knows to be in the way says more.
    final known =
        base.phase == PhotosBackupPhase.paused ||
        base.phase == PhotosBackupPhase.unreadable;
    if (start.ended && known) return base;
    return base.withRun(
      phase: PhotosBackupPhase.waiting,
      hold: start.hold,
      holdEnded: start.ended,
    );
  }

  PhotosBackupStatus _live(RunProgress run, PhotosBackupStatus base) {
    final left = run.itemsLeft;
    // An item that was sent, edited and sent again had one turn. One the server already had is
    // backed up as well.
    final done = left == null
        ? run.itemsDone
        : min(run.itemsDone + (run.alreadyBackedUp ?? 0), run.itemsOver);
    final total = left == null ? run.itemsTotal : left + run.itemsOver;
    final progress = PhotosBackupProgress(
      doneItems: done,
      // With nothing to do the library is only looked through.
      totalItems: total == 0 ? null : total,
      doneBytes: run.bytesDone,
      totalBytes: run.bytesTotal,
      endedItems: left == null
          ? run.itemsFailed + run.itemsSkipped
          : run.itemsOver - done,
      failedItems: run.itemsFailed,
      startedAt: run.startedAt,
      currentId: run.current?.localId,
      nextIds: run.next,
      savedIds: run.saved,
      currentBytesSent: run.current?.sent,
      currentBytesTotal: run.current?.bytes,
    );
    final held = run.holding;
    if (held != null) {
      return base.withRun(
        phase: PhotosBackupPhase.waiting,
        progress: progress,
        hold: PhotosBackupHold.fromCode(held) ?? PhotosBackupHold.offline,
      );
    }
    if (run.asleep) {
      return base.withRun(
        phase: PhotosBackupPhase.waiting,
        progress: progress,
        hold: PhotosBackupHold.serverBusy,
        waitingCount: [
          base.waitingCount,
          base.waiting.length,
          run.itemsWaiting,
        ].reduce((a, b) => a > b ? a : b),
      );
    }
    return base.withRun(phase: PhotosBackupPhase.backingUp, progress: progress);
  }

  PhotosBackupStatus _ended(RunProgress run, PhotosBackupStatus base) {
    final reason = run.stopReason;
    final named = reason == null ? null : PhotosBackupHold.fromCode(reason);
    // The same code as a wait that is still going; a run that ended waits for nobody.
    final hold = named == PhotosBackupHold.serverBusy
        ? PhotosBackupHold.serverStillBusy
        : named;
    // A pause the ledger remembers (a full store, with its recheck time) says more than the code.
    if (base.phase == PhotosBackupPhase.paused) {
      return base.withRun(
        phase: base.phase,
        hold: base.hold,
        lastRunError: reason == 'error',
      );
    }
    if (hold != null) {
      return base.withRun(
        phase: hold.needsPerson
            ? PhotosBackupPhase.paused
            : PhotosBackupPhase.waiting,
        hold: hold,
        // Nothing waits for it any more: only a press goes on.
        holdEnded: !hold.needsPerson,
        // What the server held back was not simply waiting for its turn. No time is given for
        // a next try: nothing starts by itself.
        waiting: hold == PhotosBackupHold.serverStillBusy
            ? [
                for (final item in base.waiting)
                  if (item.hold == PhotosBackupHold.queued ||
                      item.hold == PhotosBackupHold.notStarted ||
                      item.hold == PhotosBackupHold.serverBusy)
                    PhotosBackupWaitingItem(
                      id: item.id,
                      name: item.name,
                      hold: hold,
                    )
                  else
                    item,
              ]
            : null,
      );
    }
    final error = reason == 'error';
    if (reason == null || base.phase == PhotosBackupPhase.unreadable) {
      return base.withRun(phase: base.phase, hold: base.hold);
    }
    // The run stopped for a reason this screen has no words for, so nothing says the backup is
    // done. Until the ledger has been read again, what it said before the run is no evidence
    // either; afterwards it is, unless it would call a stopped run up to date.
    final callsItDone =
        base.phase == PhotosBackupPhase.idle &&
        base.failedCount == 0 &&
        base.waitingCount == 0;
    final known = !_awaitingRead && !callsItDone;
    return base.withRun(
      phase: known ? base.phase : PhotosBackupPhase.unknown,
      lastRunError: error,
    );
  }

  /// How many items the system delivered that are not confirmed yet; nothing is shown for a
  /// journal that cannot be asked.
  Future<int> _sent() async {
    final count = _sentConfirming;
    if (count == null) return 0;
    try {
      return await count() ?? 0;
    } on Object {
      return 0;
    }
  }

  PhotosBackupStatus _statusOf(
    LedgerStatusSnapshot snapshot,
    int sent,
    bool videos, {
    required bool refused,
  }) {
    List<AssetRow> parts(AssetRow row) => snapshot.parts[row.localId] ?? [row];
    final now = _now();
    final pause = snapshot.storagePause;
    // A pause holds until its recheck time; at that moment a run may try again.
    final paused = pause != null && now.isBefore(pause.recheckAt);
    final open = snapshot.failed > 0 || snapshot.notBackedUp > 0;
    return PhotosBackupStatus(
      phase: paused || refused
          ? PhotosBackupPhase.paused
          : open || snapshot.lastRunCompleted
          ? PhotosBackupPhase.idle
          : PhotosBackupPhase.unknown,
      hold: paused
          ? _storageHold(pause.scope)
          : refused
          ? PhotosBackupHold.signInRefused
          : null,
      retryNotBefore: paused ? pause.recheckAt.toLocal() : null,
      lastRun: snapshot.lastCompletedRun,
      failedCount: snapshot.failed,
      failed: [
        for (final row in snapshot.failedRows)
          PhotosBackupFailedItem(
            id: _idOf(row),
            name: _name(row, parts(row)),
            reason: photosBackupItemFailure(
              row,
              parts(row),
              includeVideos: videos,
              words: _words(),
            ),
          ),
      ],
      waitingCount: snapshot.notBackedUp,
      savedCount: snapshot.done,
      waitingPhotoCount: snapshot.queuedPhotos,
      waiting: [
        for (final row in snapshot.openRows) _waitingItem(row, parts(row), now),
      ],
      leftOutCount: snapshot.leftOutByPerson,
      leftOut: [
        for (final row in snapshot.leftOutByPersonRows)
          _waitingItem(row, parts(row), now),
      ],
      sentCount: sent,
      unreadSharedCount: snapshot.unreadShared,
      mixedUpCount: snapshot.mixedUpShared,
      withoutEditCount: snapshot.withoutEdit,
      withoutEdit: [
        for (final row in snapshot.withoutEditRows)
          (id: _idOf(row), name: _name(row, parts(row))),
      ],
      tooLargeCount: snapshot.tooLarge,
      tooLarge: [
        for (final row in snapshot.tooLargeRows)
          _waitingItem(
            row,
            parts(row),
            now,
            detail: photosBackupTooLargePart(row, parts(row), words: _words()),
          ),
      ],
    );
  }

  String _name(AssetRow row, List<AssetRow> parts) =>
      _describe?.call(row, parts) ?? photosBackupItemName(row, parts, _words());

  PhotosBackupWaitingItem _waitingItem(
    AssetRow row,
    List<AssetRow> parts,
    DateTime now, {
    String? detail,
  }) {
    final until = row.retryNotBefore;
    final wait = until == null
        ? null
        : DateTime.fromMillisecondsSinceEpoch(until, isUtc: true);
    // A wait whose time has come is no wait: the item is ready for the next run.
    final active = wait != null && now.isBefore(wait);
    final hold = BackupLedger.isSharedWait(row.lastProblem)
        // A shared item's wait is for iCloud, not for the server.
        ? PhotosBackupHold.unreadableShared
        : active
        ? PhotosBackupHold.serverBusy
        : _holdOf(row);
    final stuck =
        row.attempts >= BackupLedger.maxAttempts &&
        const {
          PhotosBackupHold.originalCloud,
          PhotosBackupHold.originalEdit,
          PhotosBackupHold.unreadableOriginal,
          PhotosBackupHold.unreadableShared,
        }.contains(hold);
    return PhotosBackupWaitingItem(
      id: _idOf(row),
      name: _name(row, parts),
      canLeaveOut: stuck,
      // Only where there is an edit to do without, of a photo or video of one's own.
      canUseOriginal:
          stuck &&
          hold == PhotosBackupHold.originalEdit &&
          !BackupLedger.isOriginalChosen(row.lastProblem) &&
          // A linked file that is not the original would be refused.
          row.fileId == null &&
          row.sharedAlbumIds == null &&
          (row.resource == 'photo' || row.resource == 'video'),
      detail: detail ?? _systemErrorLine(row, _words()),
      hold: hold,
      retryAt: active ? wait.toLocal() : null,
    );
  }
}

PhotosBackupHold _storageHold(StorageScope scope) => switch (scope) {
  StorageScope.account => PhotosBackupHold.storageFullAccount,
  StorageScope.household => PhotosBackupHold.storageFullHousehold,
  StorageScope.instance => PhotosBackupHold.storageFullInstance,
  StorageScope.unknown => PhotosBackupHold.storageFull,
};

BackupWords _english() => const EnglishBackupWords();

String _idOf(AssetRow row) => '${row.localId}|${row.resource}';

PhotosBackupHold _holdOf(AssetRow row) {
  if (row.status == 'skipped') {
    return row.lastProblem == PhotosBackupHold.tooLarge.code
        ? PhotosBackupHold.tooLarge
        : PhotosBackupHold.leftOut;
  }
  if (row.status == 'hashing' && row.blake3 == null) {
    if (row.lastProblem == OriginalWait.location.problem) {
      return PhotosBackupHold.waitingForLocation;
    }
    final why = BackupLedger.waitReason(row.lastProblem)?.split(':').first;
    if (why == OriginalWait.unreadable.problem) {
      return PhotosBackupHold.unreadableOriginal;
    }
    for (final hold in const [
      PhotosBackupHold.originalOffline,
      PhotosBackupHold.originalPhoneFull,
      PhotosBackupHold.originalCloud,
      PhotosBackupHold.originalEdit,
    ]) {
      if (why == hold.code) return hold;
    }
  }
  return row.status == 'pending' && row.lastProblem != null
      ? PhotosBackupHold.retrying
      : PhotosBackupHold.queued;
}

// The code kept after a reason that does not say enough by itself.
String? _systemErrorLine(AssetRow row, BackupWords words) {
  final problem = BackupLedger.waitReason(row.lastProblem);
  if (problem == null || !problem.startsWith('original-')) return null;
  final colon = problem.indexOf(':');
  return colon < 0 ? null : words.errorCode(problem.substring(colon + 1));
}

/// What a list row calls the item of [parts] (else of [row] alone): its kind and the day it was
/// taken (else last changed), because the ledger holds no file name for an item that was not
/// sent yet.
String photosBackupItemName(
  AssetRow row, [
  List<AssetRow>? parts,
  BackupWords words = const EnglishBackupWords(),
]) {
  final resources = {
    for (final part in parts ?? [row]) part.resource,
  };
  final kind = resources.contains('paired_video')
      ? BackupItemKind.livePhoto
      : resources.contains('photo')
      ? BackupItemKind.photo
      : resources.contains('video')
      ? BackupItemKind.video
      : BackupItemKind.other;
  return words.itemName(
    kind,
    DateTime.fromMillisecondsSinceEpoch(row.takenAt ?? row.modifiedAt),
  );
}

/// The words for a failed item's problem [code], naming what [resource] is. Only a fixed set
/// of codes has words; any other code, and no code, gets a plain sentence, so a row never shows
/// raw text. [part] names the one half of an item that failed, the video of a Live Photo say.
String photosBackupFailureReason(
  String? code, {
  required String resource,
  TargetPlatform? platform,
  BackupItemPart? part,
  BackupWords words = const EnglishBackupWords(),
}) => words.failure(
  code,
  part:
      part ??
      switch (resource) {
        'video' => BackupItemPart.video,
        'paired_video' => BackupItemPart.livePhoto,
        _ => BackupItemPart.photo,
      },
  device: deviceWord(platform),
  android: (platform ?? defaultTargetPlatform) == TargetPlatform.android,
);

// The names of the two halves of an item kept as a pair; null for any other item.
({BackupItemPart photo, BackupItemPart other})? _halves(List<AssetRow> parts) {
  final resources = {for (final part in parts) part.resource};
  if (!resources.contains('photo') || resources.length < 2) return null;
  return (
    photo: BackupItemPart.stillHalf,
    other: resources.contains('paired_video')
        ? BackupItemPart.videoHalf
        : BackupItemPart.otherHalf,
  );
}

/// Why the failed item of [parts] failed; with one half failed it says which, and that the
/// other one is on Stube when it is.
String photosBackupItemFailure(
  AssetRow row,
  List<AssetRow> parts, {
  required bool includeVideos,
  TargetPlatform? platform,
  BackupWords words = const EnglishBackupWords(),
}) {
  final names = _halves(parts);
  final failed = [
    for (final part in parts)
      if (partState(part, includeVideos: includeVideos) == PartState.failed)
        part,
  ];
  if (names == null || failed.length != 1) {
    return photosBackupFailureReason(
      row.lastProblem,
      resource: parts.any((part) => part.resource == 'paired_video')
          ? 'paired_video'
          : parts.first.resource,
      platform: platform,
      words: words,
    );
  }
  final still = row.resource == 'photo';
  final other = parts.firstWhere((part) => (part.resource == 'photo') != still);
  final rest = still ? names.other : names.photo;
  final reason = photosBackupFailureReason(
    row.lastProblem,
    resource: row.resource,
    platform: platform,
    part: still ? names.photo : names.other,
    words: words,
  );
  return switch (other.status) {
    'done' => '$reason ${words.restOnStube(rest)}',
    'skipped' when other.lastProblem == PhotosBackupHold.tooLarge.code =>
      '$reason ${words.restTooLarge(rest)}',
    _ => reason,
  };
}

/// For an item with one half too large and the other on Stube, which is which; null otherwise.
String? photosBackupTooLargePart(
  AssetRow row,
  List<AssetRow> parts, {
  BackupWords words = const EnglishBackupWords(),
}) {
  final names = _halves(parts);
  if (names == null) return null;
  final still = row.resource == 'photo';
  final other = parts.firstWhere((part) => (part.resource == 'photo') != still);
  if (other.status != 'done') return null;
  final (there, here) = still
      ? (names.other, names.photo)
      : (names.photo, names.other);
  return '${words.restOnStube(there)} ${words.restTooLarge(here)}';
}
