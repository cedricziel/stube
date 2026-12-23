import 'dart:async';
import 'dart:io' show FileSystemException;
import 'dart:math';

import 'package:flutter/foundation.dart' show visibleForTesting;

import 'album_adder.dart';
import 'album_guard.dart' show AlbumListing;
import 'destination_rules.dart' show DestinationOffer;
import 'import_cancellation.dart';
import 'import_linker.dart';
import 'import_planner.dart';
import 'import_queue.dart';
import 'import_reasons.dart';
import 'import_uploader.dart';
import 'landing_folder.dart';
import 'library_adapters.dart' show importRequestHashLimit;
import 'remote_access.dart';
import 'server_pace.dart';
import 'share_eligibility.dart';
import 'share_intake.dart';
import 'staged_files.dart';
import 'staging_area.dart';

/// Where a batch is in the foreground import.
enum ImportPhase {
  /// Waiting behind an earlier share.
  queued,

  /// Making the landing folder ready.
  preparing,

  /// Hashing the staged copies and asking the server what it holds.
  planning,

  /// Uploading and linking.
  sending,

  /// The run stopped with work left: [ImportProgress.pausedFor] says why, and
  /// [ForegroundImport.resume] runs it again.
  paused,

  /// Every file is linked, in the library already, or left out.
  done,

  /// The person cancelled it, or the account signed out.
  cancelled,
}

/// What the progress row shows for one batch: counts and a phase, never a path,
/// a URI or a file name.
final class ImportProgress {
  /// A reading of [batchId].
  const ImportProgress({
    required this.batchId,
    required this.phase,
    required this.total,
    required this.settled,
    this.leftOut = 0,
    this.bytesDone = 0,
    this.bytesTotal = 0,
    this.pausedFor,
    this.goesOnByItself = false,
    this.createdAt,
  });

  /// The batch the row is for.
  final String batchId;

  /// Where the batch is.
  final ImportPhase phase;

  /// How many files the share holds.
  final int total;

  /// How many of them are finished (linked, in the library, or left out). It
  /// never goes down during a run.
  final int settled;

  /// How many of the [settled] files were left out, not added (a file already
  /// in the library, or one the share did not keep): `settled - leftOut` files
  /// were uploaded and linked.
  final int leftOut;

  /// How many bytes of the share are up: the bytes of the finished files and of the files
  /// whose upload is done, plus what the server has confirmed of the upload that runs. It
  /// never goes down during a run.
  final int bytesDone;

  /// The bytes of every file of the share; 0 while no file has a size.
  final int bytesTotal;

  /// The engine's own reason when [phase] is [ImportPhase.paused] (an item's
  /// hold or wait reason, or a send block of the queue such as `offline`).
  final String? pausedFor;

  /// Whether a paused run goes on without the person: the engine resumes it itself when the
  /// network allows it, a wait it parked an item with is over, or a server it could not ask
  /// answers. False when nothing waits for it but the person (a refusal, another account, a
  /// shared folder, no room), and always false unless [phase] is [ImportPhase.paused].
  final bool goesOnByItself;

  /// When the share was made, from the batch's own row; null when a reading is made without it.
  final DateTime? createdAt;
}

/// How [ForegroundImport.submit] ended.
enum Submission {
  /// The batch is adopted and waits its turn or runs.
  queued,

  /// The share was confirmed for a household the session is not bound to:
  /// nothing is sent and nothing is deleted.
  parked,

  /// The confirmation or the adoption did not go through.
  refused,
}

/// How [ForegroundImport.submitDetailed] ended: the [submission] and, when the
/// gate was asked, what it said about the confirmation.
final class SubmitResult {
  /// A [submission], with the gate's [confirmation] when it was asked.
  const SubmitResult(this.submission, {this.confirmation});

  /// How [ForegroundImport.submit] would have ended.
  final Submission submission;

  /// The gate's answer; null when the engine was signed out and asked nothing.
  final ConfirmOutcome? confirmation;
}

/// How a library check ended.
enum LibraryCheckOutcome {
  /// The library was asked and answered.
  checked,

  /// No file of the share could be looked up (none was added with a hash).
  nothing,

  /// The share is not finished, is not this account's, or the library cannot be asked now.
  notNow,

  /// The library refused the look.
  denied,

  /// The server asked to slow down.
  rateLimited,

  /// The look got no answer. Not the same as "not found".
  couldNotCheck,
}

/// What a library check found: how many files, and how many it did not find.
final class LibraryCheck {
  /// A check that ended as [outcome].
  const LibraryCheck(this.outcome, {this.found = 0, this.notFound = 0});

  /// How it ended.
  final LibraryCheckOutcome outcome;

  /// Files found in the library (only for [LibraryCheckOutcome.checked]).
  final int found;

  /// Files not found (only for [LibraryCheckOutcome.checked]).
  final int notFound;
}

class _Run {
  _Run(this.batchId, this.total, this.createdAt) : settled = 0, leftOut = 0;

  final String batchId;
  final DateTime? createdAt;
  final ImportCancel token = ImportCancel();
  ImportPhase phase = ImportPhase.queued;
  int total;
  int settled;
  int leftOut;
  String? pausedFor;
  bool goesOn = false;

  // Every file still open waits for the person, who has the buttons of the file for it: a Resume
  // of the share would find nothing to run.
  bool onlyFilesWait = false;

  // What of each item's bytes is up, by item id: whole once it is uploaded or settled, the
  // server's confirmed offset while its upload runs. Only ever raised.
  final Map<String, int> sent = {};
  int bytesTotal = 0;

  // The first reason a step of this pass gave for leaving an item as it was.
  String? note;

  // The run stopped on a failure that asking again does not mend (a defect, a staged file that
  // cannot be read): nothing resumes it by itself.
  bool failed = false;

  // How many times the watch resumed the run for what the queue holds no wait for, and when it
  // may do so again (on the engine's own clock).
  int softTries = 0;
  Duration softAt = Duration.zero;
  int softSettled = 0;
}

/// The foreground import: one share at a time, from a staged and confirmed share
/// to uploaded and linked files, through the existing planner, uploader and
/// linker (photos-share-import task 4.3).
///
/// It decides nothing the services do not: failures are classified by them, a
/// retryable one pauses the batch with their reason. A share that arrives while
/// another runs is adopted at once and waits its turn; it never replaces the
/// running one. Nothing starts by itself: the owner calls [submit].
final class ForegroundImport {
  /// Imports through the given services, all bound to one account's [queue] and
  /// [area].
  ForegroundImport({
    required this.intake,
    required this.queue,
    required this.area,
    required this.planner,
    required this.uploader,
    required this.linker,
    required this.landing,
    required this.cancellation,
    this.albumAdder,
    this.watchEvery = const Duration(seconds: 1),
    this.refreshConditions,
    this.networkRetryEvery = const Duration(seconds: 5),
    this.staleEvery = const Duration(hours: 1),
    this.library,
    this.libraryCheckLimit = importRequestHashLimit,
    this.libraryLooks = defaultLibraryLooks,
    DateTime Function()? now,
    this.pace,
    @visibleForTesting this.beforeCheck,
    @visibleForTesting this.beforeRecover,
    @visibleForTesting this.beforeJoin,
  }) : _now = now ?? DateTime.now {
    // Fail closed before any request: an adder over another handle would claim
    // and write rows this engine's generation does not own.
    final adder = albumAdder;
    if (adder != null && !identical(adder.queue, queue)) {
      throw ArgumentError.value(
        albumAdder,
        'albumAdder',
        'is not bound to the queue of this import',
      );
    }
  }

  /// The album step, for a batch whose destination is an album: null (the
  /// default) drives no album step, as before. It must work over [queue]
  /// itself, else the constructor throws an [ArgumentError].
  final AlbumAdder? albumAdder;

  /// Runs in [submit] and [resumePending] once a share's items are read and
  /// before the run is entered or joined (tests let another call in there).
  @visibleForTesting
  final Future<void> Function(String batchId)? beforeJoin;

  /// Runs before [resumePending] looks at each adopted batch it found (tests
  /// move the session or the generation there).
  @visibleForTesting
  final Future<void> Function(String batchId)? beforeRecover;

  /// Runs at the start of each check of an upload in flight (tests slow it).
  @visibleForTesting
  final Future<void> Function()? beforeCheck;

  /// How often an upload in flight checks that its account's generation is
  /// still the live one.
  final Duration watchEvery;

  /// Reads the phone's network again, so the queue's claim sees it as it is now and not as it
  /// was a few seconds ago (a phone does not tell a background app about its network). Asked
  /// before each run starts and before a paused batch is looked at again.
  final Future<void> Function()? refreshConditions;

  /// How often a batch that paused for the network is looked at again.
  final Duration networkRetryEvery;

  /// The library the person's check looks files up in (design A28); null: no check is offered.
  final LibraryLookup? library;

  /// The most hashes one request of the check carries.
  final int libraryCheckLimit;

  /// How often a paused share is looked at for files whose week ran out ([holdStale]).
  final Duration staleEvery;

  /// How long to wait before each look, after a share is done, for the library's assets of the
  /// files it added (Photos makes an asset from the file's event a moment after the link, design
  /// D6). One look per entry and no more: the look has an end.
  final List<Duration> libraryLooks;

  /// The waits of [libraryLooks] by default: the album step's own backoff, up to a minute.
  static const defaultLibraryLooks = [
    Duration(seconds: 1),
    Duration(seconds: 2),
    Duration(seconds: 4),
    Duration(seconds: 8),
    Duration(seconds: 16),
    Duration(seconds: 32),
  ];

  /// What the server has said about its pace. When it refuses (`429`), the first refusal ends the
  /// pass over the items and the whole import waits once, then goes on by itself: the limit is on
  /// the client, so the items waiting behind the refused one would only be refused too.
  final ServerPace? pace;

  // The clock the queue's waits are read on (the one its steps park items by).
  final DateTime Function() _now;

  /// Confirms and adopts staged shares.
  final ShareIntake intake;

  /// The account's queue.
  final ImportQueue queue;

  /// The account's staging.
  final StagingArea area;

  /// Decides what each file still needs.
  final ImportPlanner planner;

  /// Uploads the bytes the server does not hold.
  final ImportUploader uploader;

  /// Creates the Files entries.
  final ImportLinker linker;

  /// Makes the private landing folder ready.
  final LandingFolders landing;

  /// Cancels a batch or the whole account's work.
  final ImportCancellation cancellation;

  final StreamController<ImportProgress> _events = StreamController.broadcast();
  final Map<String, _Run> _runs = {};
  final List<_Run> _waiting = [];
  final Set<String> _cleanupOwed = {};
  Future<void>? _worker;
  _Run? _running;
  bool _signedOut = false;

  /// Whether the engine was signed out or the run that is going on was
  /// cancelled. The composition's `isCurrent` reads it, so a request of that
  /// run, made through an adapter built once for the session, is not sent.
  bool get runStopped => _signedOut || (_running?.token.isCancelled ?? false);

  /// The most checks of an upload's session that ran at once (tests).
  @visibleForTesting
  int get checksInFlightPeak => _peak;

  int _checking = 0;
  int _peak = 0;

  /// Every change of a batch's progress, in order.
  Stream<ImportProgress> get progress => _events.stream;

  /// The id of a batch whose files the library now holds assets of (or some of them): what the
  /// Library shows has changed, so it looks again. At most once per look of [libraryLooks].
  Stream<String> get libraryChanged => _libraryEvents.stream;
  final StreamController<String> _libraryEvents = StreamController.broadcast();

  /// The progress of [batchId] now, or null for a batch this engine did not take.
  ImportProgress? current(String batchId) {
    final run = _runs[batchId];
    return run == null ? null : _reading(run);
  }

  /// The bytes of each item of [batchId] that are up, by item id (whole once uploaded, the server's
  /// confirmed offset while the upload runs); empty for a batch this engine did not take.
  Map<String, int> itemBytes(String batchId) =>
      Map.unmodifiable(_runs[batchId]?.sent ?? const <String, int>{});

  /// The reading of every share this engine has taken, ended ones included.
  List<ImportProgress> readings() => [
    for (final r in _runs.values) _reading(r),
  ];

  /// When [batch] was made, from its own row.
  static DateTime? batchTime(ImportBatchRow? batch) => batch == null
      ? null
      : DateTime.fromMillisecondsSinceEpoch(batch.createdAt);

  ImportProgress _reading(_Run run) => ImportProgress(
    batchId: run.batchId,
    phase: run.phase,
    total: run.total,
    settled: run.settled,
    leftOut: run.leftOut,
    bytesDone: run.sent.values.fold(0, (a, b) => a + b),
    bytesTotal: run.bytesTotal,
    pausedFor: run.phase == ImportPhase.paused ? run.pausedFor : null,
    goesOnByItself: run.phase == ImportPhase.paused && run.goesOn,
    createdAt: run.createdAt,
  );

  void _set(
    _Run run,
    ImportPhase phase, {
    String? pausedFor,
    bool goesOn = false,
  }) {
    // A stop is final: a step that finishes late does not bring the row back.
    if (run.phase == ImportPhase.cancelled) return;
    run.phase = phase;
    run.pausedFor = pausedFor;
    run.goesOn = goesOn;
    _events.add(_reading(run));
    if (phase == ImportPhase.paused) _pauses++;
    if (phase == ImportPhase.paused && !_disposed) {
      _networkWatch ??= Timer.periodic(networkRetryEvery, (_) => _watchWaits());
      _staleWatch ??= Timer.periodic(staleEvery, (_) => _holdStaleQuietly());
    }
  }

  // Pauses [run] for [reason], with what the engine itself will do about it: the same questions
  // the watch asks later, asked once here so the reading never has to be guessed from the reason's
  // name.
  Future<void> _pause(_Run run, String? reason) async {
    final name = reason ?? 'waiting';
    try {
      // What the files wait for now: a pause before the plan (a landing folder that refuses) is
      // read from the rows too, or it keeps what an earlier pause found.
      await _tally(run);
    } on Object {
      // The queue cannot be read (closed with its store): the pause goes on with what it had.
    }
    _set(
      run,
      ImportPhase.paused,
      pausedFor: name,
      goesOn: await _pauseGoesOn(run, name),
    );
  }

  Future<bool> _pauseGoesOn(_Run run, String reason) async {
    if (run.failed || _signedOut || _disposed || queue.isClosing) return false;
    try {
      if (_networkReasons.contains(reason)) return true;
      final block = await queue.sendBlockFor(run.batchId);
      if (_networkReasons.contains(block)) return true;
      return block == null && await _expectedRetry(run) != null;
    } on Object {
      return false;
    }
  }

  // The reasons of the queue's send block that the phone's network clears by itself.
  static const _networkReasons = {'offline', 'waiting_for_wifi', 'roaming'};

  // How long the wait between two resumes of a run that got nowhere is: the network watch's period
  // doubling, to [_softCap] times it (a minute at the default 5 s), for as long as the server is
  // not there.
  static const _softCap = 12;

  Timer? _networkWatch;
  Timer? _staleWatch;
  bool _watching = false;
  bool _disposed = false;
  // How many times a run paused: a look at the paused runs that saw it change while it awaited
  // the queue does not stop the watch.
  int _pauses = 0;
  final Stopwatch _elapsed = Stopwatch()..start();

  // A paused batch goes on by itself when the queue says it can, whatever reason its row shows
  // (spec "No network": uploads when a connection returns). What decides is the queue's state:
  // - the batch may not send now for the network: the phone's network is read again, and the
  //   batch goes on when the block is gone;
  // - the batch may send and an item was parked with a wait (a lost connection, a busy server):
  //   it goes on when that wait is over, never before;
  // - the batch may send and an item has work no wait explains (a lookup that could not be made,
  //   a landing folder the server could not be asked about): it goes on after a wait that
  //   doubles up to a minute, for as long as that is all that is wrong; a wait that is over but
  //   whose run stopped before reaching the item is treated the same;
  // - anything else (a batch held for the person, held items, the session, the household,
  //   storage, a failure that asking again does not mend) waits for the person and is not looked
  //   at again until the next pause.
  // One look at a time; the timer ends with the last run it watches, the sign-out and the queue
  // (a queue that cannot be read).
  Future<void> _watchWaits() async {
    if (_watching) return;
    _watching = true;
    final pausesBefore = _pauses;
    try {
      final paused = [
        for (final run in _runs.values)
          if (run.phase == ImportPhase.paused && !run.failed) run,
      ];
      if (paused.isEmpty || _signedOut || queue.isClosing) {
        _stopNetworkWatch();
        return;
      }
      Future<Map<_Run, String?>> blocks() async => {
        for (final run in paused) run: await queue.sendBlockFor(run.batchId),
      };
      var block = await blocks();
      if (block.values.any(_networkReasons.contains)) {
        await _refreshed();
        block = await blocks();
      }
      var watched = false;
      for (final MapEntry(key: run, value: reason) in block.entries) {
        if (run.phase != ImportPhase.paused || _signedOut) continue;
        if (_networkReasons.contains(reason)) {
          run.softTries = 0;
          watched = true;
        } else if (reason == null && await _goesOn(run)) {
          watched = true;
        } else {
          await _notWatched(run, reason);
        }
      }
      // A run that paused while this look was awaiting the queue was not asked about: the watch
      // goes on and the next look asks.
      if (!watched && _pauses == pausesBefore) _stopNetworkWatch();
    } on Object {
      // The queue cannot be read (closed with its store): nothing left to watch. The person's
      // Resume and the next pause start the watch again.
      _stopNetworkWatch();
      for (final run in _runs.values) {
        if (run.phase == ImportPhase.paused) _stopSaying(run, run.pausedFor);
      }
    } finally {
      _watching = false;
    }
  }

  // The watch looked at the paused [run] and found nothing it goes on for: what it said it waited
  // for (the network) is over or was never the whole reason, so the reading says what it waits for
  // now, [block] or the reason of an open item, and that the engine does not go on by itself.
  Future<void> _notWatched(_Run run, String? block) async {
    if (!run.goesOn) return;
    var present = block;
    if (present == null) {
      for (final row in await queue.items(run.batchId)) {
        if (!settledStates.contains(row.state) && row.reason != null) {
          present = row.reason;
          break;
        }
      }
    }
    _stopSaying(run, present);
  }

  void _stopSaying(_Run run, String? reason) {
    if (!run.goesOn || run.phase != ImportPhase.paused) return;
    run.goesOn = false;
    run.pausedFor = reason ?? run.pausedFor;
    _events.add(_reading(run));
  }

  // What a paused [run], which the queue lets send, waits for when the person is not needed: null
  // when nothing but the person ends it, else the earliest time an item's wait is over, and
  // whether some item has work no wait explains.
  Future<({bool unexplained, DateTime? due})?> _expectedRetry(_Run run) async {
    // A batch held for the person (a shared landing folder, a folder it may not read) is not
    // looked at: the queue's send block does not report a hold, so it is read here. Only the
    // hold of a server that could not be asked (`folder_unknown`) is a wait that ends by itself.
    final owner = await queue.batch(run.batchId);
    if (owner == null) return null;
    final unreachable = owner.state == 'held';
    if (unreachable && owner.reason != 'folder_unknown') return null;
    DateTime? due;
    var unexplained = unreachable;
    for (final item in await queue.items(run.batchId)) {
      if (!_wanted(item.state)) continue;
      final reason = item.reason ?? '';
      if (reason == ImportQueue.signInWait ||
          reason.startsWith('insufficient_storage')) {
        continue;
      }
      final at = item.nextAttemptAt;
      if (at == null) {
        unexplained = true;
      } else {
        final when = DateTime.fromMillisecondsSinceEpoch(at, isUtc: true);
        if (due == null || when.isBefore(due)) due = when;
      }
    }
    if (!unexplained && due == null) return null;
    return (unexplained: unexplained, due: due);
  }

  // Whether the paused [run], which the queue lets send, goes on without the person: it is
  // resumed when its time has come, and true says it is still to be looked at.
  Future<bool> _goesOn(_Run run) async {
    final expected = await _expectedRetry(run);
    if (expected == null) return false;
    final (:unexplained, :due) = expected;
    // A wait that is not over yet is waited out; one that is over, or none at all, is the watch's
    // to act on, however often it was resumed: the time of an item stays in the past while the
    // run stops before it (a held folder, a lookup that fails), so every resume that gets
    // nowhere makes the next wait longer, and a resume that settled something starts it over.
    if (!unexplained && _now().toUtc().isBefore(due!)) return true;
    if (run.settled > run.softSettled) run.softTries = 0;
    if (_elapsed.elapsed >= run.softAt) {
      final wait =
          networkRetryEvery * min(1 << min(run.softTries, 16), _softCap);
      run.softTries++;
      run.softSettled = run.settled;
      run.softAt = _elapsed.elapsed + wait;
      _requeue(run);
    }
    return true;
  }

  /// The account's import is over (its session ended): nothing looks at a paused run again.
  void stopWatching() {
    _disposed = true;
    _stopNetworkWatch();
    _stopStaleWatch();
    for (final MapEntry(key: done, value: timer) in _looking.entries.toList()) {
      timer.cancel();
      if (!done.isCompleted) done.complete(false);
    }
    _looking.clear();
  }

  // The waits of the look for the library's assets that are running.
  final Map<Completer<bool>, Timer> _looking = {};

  // False when the import was stopped before [wait] was over.
  Future<bool> _waitToLook(Duration wait) {
    final done = Completer<bool>();
    _looking[done] = Timer(wait, () {
      _looking.remove(done);
      if (!done.isCompleted) done.complete(!_disposed);
    });
    return done.future;
  }

  // A share that is done changed the Library once Photos holds the assets of what it added. The
  // album step already learned the assets of an album share; for the rest the engine asks the
  // library by hash after each wait of [libraryLooks] and stops at the last or when every asset
  // is found. Never a look past that, and none for a share that added nothing.
  Future<void> _watchLibrary(_Run run) async {
    try {
      final added = [
        for (final r in await queue.items(run.batchId))
          if (r.state == 'done' && r.fileId != null) r,
      ];
      if (added.isEmpty) return;
      final waiting = {
        for (final r in added)
          if (r.assetId == null && r.blake3 != null) r.blake3!,
      };
      if (waiting.length < added.length) _tellLibrary(run.batchId);
      for (final wait in libraryLooks) {
        if (waiting.isEmpty || !await _waitToLook(wait)) return;
        if (_signedOut || _disposed || !_bound) return;
        try {
          final found = await planner.library.lookup(waiting.toList());
          if (found.isEmpty) continue;
          waiting.removeAll(found.keys);
          _tellLibrary(run.batchId);
        } on Exception {
          // This look found nothing out; the next one asks again.
        }
      }
    } on Object {
      // The queue closed under the look: the import is over.
    }
  }

  /// Says the library changed, as if a look had found assets; for tests.
  @visibleForTesting
  void tellLibraryForTest(String batchId) => _tellLibrary(batchId);

  void _tellLibrary(String batchId) {
    if (!_disposed && !_libraryEvents.isClosed) _libraryEvents.add(batchId);
  }

  void _stopNetworkWatch() {
    _networkWatch?.cancel();
    _networkWatch = null;
  }

  void _stopStaleWatch() {
    _staleWatch?.cancel();
    _staleWatch = null;
  }

  // The files the person's last library check did not find, by share: only what is shown.
  final Map<String, Set<String>> _notFound = {};

  /// The ids of the files the last [checkLibrary] of [batchId] did not find. Only what the lines
  /// say: no state or asset of them was changed.
  Set<String> libraryNotFound(String batchId) => _notFound[batchId] ?? const {};

  /// The person asks whether the files of the finished share [batchId] are in the library
  /// (design A28). Only on this call, never while the share runs or waits: it looks up the hash of
  /// every `done` file that has one (also those with an asset recorded), in requests of at most
  /// [libraryCheckLimit], and nothing but hashes is sent. A file found has its asset recorded
  /// when it had none. A file not found is only listed ([libraryNotFound]): neither its state nor
  /// its asset is touched, since the lookup leaves out what is hidden, in the trash or not made
  /// yet. A look that was refused or failed changes and lists nothing, and says which it was.
  Future<LibraryCheck> checkLibrary(String batchId) async {
    final lookup = library;
    if (lookup == null || _signedOut || _disposed || !await _scopeLive()) {
      return const LibraryCheck(LibraryCheckOutcome.notNow);
    }
    final run = _runs[batchId];
    if (run != null && _active(run)) {
      return const LibraryCheck(LibraryCheckOutcome.notNow);
    }
    final batch = await queue.batch(batchId);
    final rows = await queue.items(batchId);
    if (batch == null ||
        batch.state == 'cancelled' ||
        rows.any((r) => !settledStates.contains(r.state))) {
      return const LibraryCheck(LibraryCheckOutcome.notNow);
    }
    final looked = [
      for (final r in rows)
        if (r.state == 'done' && r.blake3 != null) r,
    ];
    if (looked.isEmpty) return const LibraryCheck(LibraryCheckOutcome.nothing);
    final hashes = {for (final r in looked) r.blake3!}.toList();
    final found = <String, String>{};
    try {
      for (var i = 0; i < hashes.length; i += libraryCheckLimit) {
        found.addAll(
          await lookup.lookup(
            hashes.sublist(i, min(i + libraryCheckLimit, hashes.length)),
          ),
        );
      }
    } on RemoteAccessDenied {
      return const LibraryCheck(LibraryCheckOutcome.denied);
    } on RemoteFailure catch (e) {
      return LibraryCheck(
        e.kind == RemoteFailureKind.rateLimited
            ? LibraryCheckOutcome.rateLimited
            : LibraryCheckOutcome.couldNotCheck,
      );
    } on Object {
      return const LibraryCheck(LibraryCheckOutcome.couldNotCheck);
    }
    if (_signedOut || _disposed || !await _scopeLive()) {
      return const LibraryCheck(LibraryCheckOutcome.notNow);
    }
    final missing = <String>{};
    var inLibrary = 0;
    for (final r in looked) {
      final asset = found[r.blake3];
      if (asset == null) {
        missing.add(r.id);
        continue;
      }
      inLibrary++;
      if (r.assetId == null) await queue.recordFoundInLibrary(r.id, asset);
    }
    _notFound[batchId] = missing;
    if (_runs[batchId] case final run?) await _count(run);
    return LibraryCheck(
      LibraryCheckOutcome.checked,
      found: inLibrary,
      notFound: missing.length,
    );
  }

  Future<void> _holdStaleQuietly() async {
    if (_disposed || !_runs.values.any((r) => r.phase == ImportPhase.paused)) {
      _stopStaleWatch();
      return;
    }
    try {
      await holdStale();
    } on Object {
      // The queue cannot be read (closed with its store): the next look or the next start asks again.
    }
  }

  /// Holds for the person every file whose week ran out ([ImportQueue.holdUnfinished], design A27)
  /// and says so in the reading of a paused share; returns how many it held. A share that is
  /// queued or running is left alone: it may be mid-request, and its own steps are the ones that
  /// settle it, so it is looked at when it pauses or at the next start. [resumePending] asks
  /// before it sends anything.
  Future<int> holdStale() async {
    if (_signedOut || _disposed || !await _scopeLive()) return 0;
    var held = 0;
    for (final listed in await queue.batches()) {
      final run = _runs[listed.id];
      if (run != null && _active(run)) continue;
      final n = await queue.holdUnfinished(_now(), batchIds: {listed.id});
      if (n == 0) continue;
      held += n;
      final after = _runs[listed.id];
      if (after != null && after.phase == ImportPhase.paused) {
        await _pause(after, 'unfinished');
      }
    }
    return held;
  }

  /// Confirms [share] (the person's Add) and adopts it into the queue; the
  /// import starts at once when nothing else runs, else it waits its turn.
  Future<Submission> submit(
    StagedShare share, {
    ConfirmedChoices? choices,
  }) async => (await submitDetailed(share, choices: choices)).submission;

  /// [submit] with the gate's answer: a refusal says whether the share was
  /// confirmed (and only the adoption did not go through) or why it was not.
  Future<SubmitResult> submitDetailed(
    StagedShare share, {
    ConfirmedChoices? choices,
  }) async {
    if (_signedOut) return const SubmitResult(Submission.refused);
    final decision = await intake.confirm(share, choices: choices);
    final confirmed = decision.confirmed;
    if (confirmed is! Confirmed) {
      return SubmitResult(Submission.refused, confirmation: confirmed);
    }
    return SubmitResult(
      await _taken(share.batchId, decision.adoption),
      confirmation: confirmed,
    );
  }

  Future<Submission> _taken(String batchId, Adoption? adoption) async {
    switch (adoption) {
      case Adoption.adopted:
        break;
      case Adoption.parked:
        return Submission.parked;
      default:
        return Submission.refused;
    }
    if (_signedOut) return Submission.refused;
    final total = (await queue.items(batchId)).length;
    final createdAt = batchTime(await queue.batch(batchId));
    await beforeJoin?.call(batchId);
    // Another call may have taken the batch while the items were read, and the
    // session may have ended: look at both now, with no await from here to the
    // run's entry in [_runs].
    if (!_bound) return Submission.refused;
    if (!_runs.containsKey(batchId)) _enqueue(batchId, total, createdAt);
    return Submission.queued;
  }

  /// Takes up what an earlier run of the app left, and runs what belongs to the
  /// session:
  ///
  /// - the shares the person confirmed but the app did not get to adopt (it was
  ///   stopped in between), which are adopted first;
  /// - the batches it adopted and did not finish, each from the step its items
  ///   persisted: nothing already uploaded or linked is sent again, a wait
  ///   that is not due stays a wait, and a staged file that is missing or
  ///   changed holds its item like any other run.
  ///
  /// A batch the person holds or cancelled, one that is finished, one with no
  /// file left to send, and one bound to another household stay as they are
  /// (that last one is reported as [Submission.parked]). A batch this engine
  /// already runs is not started again: the call joins it. Nothing here waits
  /// for a deadline or repeats by itself; the owner calls again.
  Future<Map<String, Submission>> resumePending() async {
    if (_signedOut) return const {};
    await _signedInAgain();
    // A file whose week ran out is the person's to decide, before anything is sent for it.
    await holdStale();
    final adopted = await intake.resume(queue);
    final taken = {
      for (final e in adopted.entries) e.key: await _taken(e.key, e.value),
    };
    return {...taken, ...await _recover(except: taken.keys.toSet())};
  }

  // A step that waited for a sign-in waits until the queue is told one happened, and nothing else
  // tells it. This engine is bound to a live session of the account, so it is told when the work
  // is taken up (a session that opens, the person's Resume): a token the server still refuses
  // parks the step again.
  Future<void> _signedInAgain() async {
    if (!_bound) return;
    try {
      await queue.resumeAfterSignIn();
    } on ImportQueueException {
      // The generation moved on (a sign-out, a new session): the caller's own checks say so.
    }
  }

  // The states in which an item still has work this engine drives.
  static const _driven = {'staged', 'hashing', 'uploading', 'linking'};

  // Whether an item has work to resume: a file step, or (with an album step) the
  // album's.
  bool _wanted(String state) =>
      _driven.contains(state) ||
      albumAdder != null && _albumStates.contains(state);

  // Whether this engine's generation is still the account's live one, before
  // any run exists: not signed out, the epoch the staging was made under, not
  // closing and not fenced.
  Future<bool> _scopeLive() async =>
      _bound && !await queue.isFenced() && _bound;

  // The batches of this account that were adopted and not finished, but those
  // the adoption just answered for [except]. Each step that awaits is followed
  // by the same check of the generation, and the batch is read again after the
  // last one, so a cancel or a hold that came meanwhile is not run over.
  Future<Map<String, Submission>> _recover({
    Set<String> except = const {},
  }) async {
    final out = <String, Submission>{};
    if (!await _scopeLive()) return out;
    for (final listed in await queue.batches()) {
      if (except.contains(listed.id)) continue;
      if (!await _scopeLive()) break;
      await beforeRecover?.call(listed.id);
      if (!await _scopeLive()) break;
      final batch = await queue.batch(listed.id);
      if (batch == null) continue;
      if (batch.state == 'held' &&
          ImportQueue.landingFolderHolds.contains(batch.reason)) {
        // Held for its landing folder (its audience, or a folder that could not be checked):
        // nothing to run, but the person's buttons (Import anyway, a new private folder) and the
        // retry of a folder the server could not be asked about act through a paused run.
        final open = (await queue.items(batch.id))
            .any((i) => !settledStates.contains(i.state));
        if (open && _runs[batch.id] == null && await _scopeLive()) {
          await _adoptHeld(batch, await queue.items(batch.id));
        }
        continue;
      }
      if (batch.state != 'staged') continue;
      final items = await queue.items(batch.id);
      final wanted = items.any((i) => _wanted(i.state));
      // Nothing to run, but every open file waits for the person's Retry or Discard.
      final onlyHeld = !wanted && _onlyFilesWait(items);
      if (!wanted && !onlyHeld) continue;
      final block = await queue.sendBlockFor(batch.id);
      if (!await _scopeLive()) break;
      if (sessionBlocks.contains(block)) {
        if (wanted) out[batch.id] = Submission.parked;
        continue;
      }
      if (onlyHeld) {
        // No await from here to the run's entry in [_runs].
        if (_runs[batch.id] == null) await _adoptHeld(batch, items);
        continue;
      }
      // No await from here to the run's entry in [_runs].
      final joined = _runs[batch.id];
      if (joined == null) _enqueue(batch.id, items.length, batchTime(batch));
      if (joined == null || _active(joined)) out[batch.id] = Submission.queued;
    }
    return out;
  }

  // Every file still open waits for the person (held, or waiting on their storage or sign-in).
  static bool _onlyFilesWait(List<ImportItemRow> items) {
    final open = items.where((r) => !settledStates.contains(r.state)).toList();
    return open.isNotEmpty &&
        open.every((r) => ImportReasons.canDiscard(r.state, r.reason));
  }

  // A share a restart found with only such files has nothing to run, but the buttons of its files
  // act through a run: it is taken up paused, sending nothing, with the reason of its first file.
  Future<void> _adoptHeld(
    ImportBatchRow batch,
    List<ImportItemRow> items,
  ) async {
    final run = _runs[batch.id] = _Run(
      batch.id,
      items.length,
      batchTime(batch),
    );
    final reason = batch.state == 'held'
        ? batch.reason
        : items
              .where((r) => !settledStates.contains(r.state))
              .map((r) => r.reason)
              .whereType<String>()
              .firstOrNull;
    await _pause(run, reason);
  }

  // A run that is waiting its turn or going on, not one that stopped.
  static bool _active(_Run run) => switch (run.phase) {
    ImportPhase.queued ||
    ImportPhase.preparing ||
    ImportPhase.planning ||
    ImportPhase.sending => true,
    ImportPhase.paused || ImportPhase.done || ImportPhase.cancelled => false,
  };

  /// The person retries [itemId] of the paused share [batchId]: the item goes on from its own step
  /// ([ImportQueue.retryPart]) and the share runs again. False when nothing was moved: no such
  /// share here, a share that does not wait for the person, another share's item, an item that
  /// does not wait for the person or is already linked.
  Future<bool> retryItem(String batchId, String itemId) async {
    final run = _askable(batchId);
    if (run == null) return false;
    final item = await queue.item(itemId);
    if (item == null || item.batchId != batchId) return false;
    if (!ImportReasons.canRetry(item.state, item.reason)) return false;
    if (!await queue.retryPart(itemId, now: _now())) return false;
    await resume(batchId);
    return true;
  }

  /// The person retries every file of the paused share [batchId] that waits for them: each goes on
  /// from its own step and the share runs once. Returns how many were moved. When the queue fails
  /// after some files were moved, those are still counted and run, and the failure is rethrown.
  Future<int> retryAll(String batchId) async {
    final run = _askable(batchId);
    if (run == null) return 0;
    var moved = 0;
    Object? failure;
    StackTrace? trace;
    try {
      for (final item in await queue.items(batchId)) {
        if (ImportReasons.canRetry(item.state, item.reason) &&
            await queue.retryPart(item.id, now: _now())) {
          moved++;
        }
      }
    } on Object catch (e, st) {
      failure = e;
      trace = st;
    }
    if (moved > 0) {
      try {
        await _count(run);
      } on Object {
        // The run's own pass counts again.
      }
      await resume(batchId);
    }
    if (failure != null) Error.throwWithStackTrace(failure, trace!);
    return moved;
  }

  /// The person discards [itemId] of the paused share [batchId]: that file is left out
  /// ([ImportQueue.discardItem]), its staged copy is deleted and nothing else of the share is
  /// touched; the share runs again so it can end when this was the last open file. The original
  /// the person shared stays where it is. False when nothing was discarded.
  Future<bool> discardItem(String batchId, String itemId) async {
    final run = _askable(batchId);
    if (run == null) return false;
    final row = await queue.discardItem(batchId, itemId);
    if (row == null) return false;
    try {
      await StagedFiles(area).delete(row);
    } on Object {
      // The copy goes with the share's staging when it ends.
    }
    await _count(run);
    await resume(batchId);
    return true;
  }

  /// What the person may decide for the paused share [batchId] whose landing folder is shared, or
  /// null: no such share here, or it is not held for its folder's audience.
  Future<FolderHold?> folderHold(String batchId) async {
    if (_askable(batchId) == null) return null;
    final batch = await queue.batch(batchId);
    if (batch == null ||
        batch.state != 'held' ||
        batch.reason != 'folder_shared') {
      return null;
    }
    final folder = await queue.landingFolder(batch.householdId);
    return FolderHold(
      importAnyway: folder?.audienceSeen != null,
      seen: folder?.audienceSeen,
      name: folder?.name,
    );
  }

  /// The person chose "Import anyway" for the shared landing folder of the paused share [batchId],
  /// having been shown the audience [shown] ([FolderHold.seen]). The folder is checked again and
  /// what it finds is acknowledged only if it is exactly what the person was shown and what the
  /// hold says now ([LandingFolders.importAnyway]); then the share goes on. Anything else is said
  /// in the answer, and the share stays paused with the reason the check found.
  Future<FolderAnswer> importAnyway(String batchId, String shown) async {
    final run = _askable(batchId);
    if (run == null) return FolderAnswer.notNow;
    return _answered(run, await landing.importAnyway(batchId, shown: shown));
  }

  /// The person chose a new private folder for the paused share [batchId] held for its shared
  /// folder: the next free name is created, recorded and checked like any other, and the share
  /// goes on into it, unless a folder above is shared too (then none is made).
  Future<FolderAnswer> chooseNewFolder(String batchId) async {
    final run = _askable(batchId);
    if (run == null) return FolderAnswer.notNow;
    final batch = await queue.batch(batchId);
    if (batch == null ||
        batch.state != 'held' ||
        batch.reason != 'folder_shared') {
      return FolderAnswer.notNow;
    }
    return _answered(run, await landing.chooseNewFolder(batchId));
  }

  // What the check of a folder decision means for the paused [run]: the share goes on, or it stays
  // paused with what the check found now, so the row says the truth and a folder the server could
  // not be asked about is tried again by the engine's own retry.
  Future<FolderAnswer> _answered(_Run run, LandingOutcome out) async {
    if (out.isReady) {
      await resume(run.batchId);
      return FolderAnswer.done;
    }
    switch (out.reason) {
      case 'folder_shared':
        return FolderAnswer.changed;
      case 'folder_unknown' || 'access':
        await _pause(run, out.reason);
        return FolderAnswer.couldNotCheck;
      case LandingOutcome.parentShared:
        return FolderAnswer.parentShared;
      default:
        return FolderAnswer.notNow;
    }
  }

  /// What the person may decide at the album step of the paused share [batchId], or null: the
  /// share is not paused here, has no album, or no file is held for the album.
  Future<AlbumHold?> albumHold(String batchId) async {
    if (_askable(batchId) == null) return null;
    final albumId = (await queue.batch(batchId))?.albumId;
    if (albumId == null) return null;
    final reasons = [
      for (final r in await queue.items(batchId))
        if (r.state == 'held' && ImportQueue.albumReasons.contains(r.reason))
          r.reason,
    ];
    if (reasons.isEmpty) return null;
    return AlbumHold(
      albumId: albumId,
      audience: reasons.any(ImportQueue.audienceReasons.contains),
    );
  }

  /// The own albums the person may add to, as the list says now; null when this engine has no
  /// album step.
  Future<DestinationOffer?> ownAlbums() async {
    final adder = albumAdder;
    return adder == null ? null : DestinationOffer.read(adder.albums);
  }

  /// The person chose "Add anyway" for the audience of the paused share [batchId]'s album, as the
  /// list showed it ([shown]: id, role and whether it is shared). It records that acknowledgement
  /// and nothing else, and the share runs again: the live check still reads the list before every
  /// add, so a list that changed since the warning (shared now, another role) holds the files
  /// again, and an album that is gone or not writable is never added to. False when nothing was
  /// recorded: no such paused share here, or [shown] is not the album the share names.
  Future<bool> addAnyway(String batchId, AlbumListing shown) async {
    final run = _askable(batchId);
    if (run == null) return false;
    final batch = await queue.batch(batchId);
    if (batch == null ||
        batch.albumId != shown.id ||
        batch.albumRole != shown.role) {
      return false;
    }
    await queue.acknowledgeAudience(
      batchId,
      albumId: shown.id,
      role: shown.role,
      shared: shown.shared,
      now: _now(),
    );
    await resume(batchId);
    return true;
  }

  /// The person chose [album] for the paused share [batchId] after being shown its audience
  /// warning ([album] carries what the list said). The share moves to that album with new add keys
  /// and the acknowledgement of this album only; files already in the first album stay there and
  /// nothing is uploaded or linked again. The live check still decides: a new album that is not
  /// writable holds the files again. False when there is no such paused share here.
  Future<bool> chooseAlbum(String batchId, AlbumListing album) async {
    final run = _askable(batchId);
    if (run == null) return false;
    await queue.chooseAlbum(batchId, albumId: album.id, role: album.role);
    await queue.acknowledgeAudience(
      batchId,
      albumId: album.id,
      role: album.role,
      shared: album.shared,
      now: _now(),
    );
    await resume(batchId);
    return true;
  }

  /// The person skipped the album of the paused share [batchId]: the files stay in the library,
  /// the album step ends ([ImportQueue.skipAlbum]) and the share can finish. False when there is
  /// no such paused share here.
  Future<bool> skipAlbum(String batchId) async {
    final run = _askable(batchId);
    if (run == null) return false;
    await queue.skipAlbum(batchId);
    await _count(run);
    await resume(batchId);
    return true;
  }

  // The run of [batchId] when the person may act on its files: this session's, not over and paused.
  _Run? _askable(String batchId) {
    final run = _runs[batchId];
    if (run == null || _signedOut || !_bound) return null;
    return run.phase == ImportPhase.paused ? run : null;
  }

  /// Whether a Resume of the paused share [batchId] would run something: not when it has no run
  /// here, is not paused, or every file still open waits for the person's Retry or Discard.
  bool canResume(String batchId) {
    final run = _runs[batchId];
    return run != null && run.phase == ImportPhase.paused && !run.onlyFilesWait;
  }

  /// Runs a paused batch again: its waits are due or the person fixed what held it.
  Future<void> resume(String batchId) async {
    final run = _runs[batchId];
    if (run == null) return;
    await _signedInAgain();
    // The person asked: the watch counts its own tries afresh.
    run.softTries = 0;
    run.softAt = Duration.zero;
    _requeue(run);
  }

  /// Whether "Use mobile data for this share" is offered for [batchId]: this session's run is paused
  /// for no other reason than that it waits for Wi-Fi.
  bool canUseMobileData(String batchId) =>
      _askable(batchId)?.pausedFor == 'waiting_for_wifi';

  /// The person allows mobile data for [batchId] and for no other share, and the share starts at
  /// once. False, and nothing changed, when it does not wait for Wi-Fi.
  Future<bool> useMobileData(String batchId) async {
    if (!canUseMobileData(batchId)) return false;
    if (!await queue.allowCellular(batchId, allowed: true)) return false;
    await resume(batchId);
    return true;
  }

  void _requeue(_Run run) {
    if (run.phase != ImportPhase.paused || _signedOut) return;
    run.phase = ImportPhase.queued;
    // The reason of the last run is not this run's.
    run.note = null;
    run.pausedFor = null;
    run.failed = false;
    _events.add(_reading(run));
    _waiting.add(run);
    _start();
  }

  void _enqueue(String batchId, int total, DateTime? createdAt) {
    final run = _runs[batchId] = _Run(batchId, total, createdAt);
    _events.add(_reading(run));
    _waiting.add(run);
    _start();
  }

  void _start() => _worker ??= _drain();

  /// Completes when nothing runs and nothing waits, after the listeners of
  /// [progress] have been given the last reading.
  Future<void> whenIdle() async {
    while (_worker != null) {
      await _worker;
    }
    await Future<void>.delayed(Duration.zero);
  }

  Future<void> _drain() async {
    try {
      while (_waiting.isNotEmpty) {
        final run = _waiting.removeAt(0);
        if (run.phase != ImportPhase.queued) continue;
        _running = run;
        try {
          await _executeThrough(run);
        } on ImportStaleGeneration {
          _set(run, ImportPhase.cancelled);
        } on ImportAccountClosing {
          _set(run, ImportPhase.cancelled);
        } on ImportBatchCancelled {
          _set(run, ImportPhase.cancelled);
        } on ImportQueueException {
          await _pause(run, 'unavailable');
        } on Exception catch (e) {
          // One share failing must not orphan the ones behind it. The reason is
          // the engine's own word for the class of failure, never the error's
          // text, which can name a path.
          run.failed = e is! RemoteFailure;
          await _pause(run, _classified(e));
        } on Error catch (e, st) {
          // A defect: the batch pauses so the rest go on, and the error is
          // reported to the zone, not swallowed.
          run.failed = true;
          await _pause(run, 'internal');
          Zone.current.handleUncaughtError(e, st);
        }
        _running = null;
      }
    } finally {
      _running = null;
      _worker = null;
    }
  }

  static String _classified(Exception e) => switch (e) {
    FileSystemException() => 'unreadable',
    RemoteAccessDenied() => 'access',
    RemoteFailure() => 'unavailable',
    _ => 'internal',
  };

  // Whether this run's generation is still the account's live one: the same
  // account, the epoch the staging was made under, not closing and not fenced.
  bool get _bound =>
      !_signedOut &&
      queue.scope == area.scope &&
      queue.epoch == area.epoch &&
      !queue.isClosing;

  Future<void> _refreshed() async {
    try {
      await refreshConditions?.call();
    } on Object {
      // The cache keeps what it had; a failed read counts as no network there.
    }
  }

  Future<bool> _live(_Run run) async =>
      _bound && !run.token.isCancelled && !await queue.isFenced() && _bound;

  Future<void> _execute(_Run run) async {
    final id = run.batchId;
    if (!await _live(run)) return _settle(run);
    // The server's wait may still be open (a run before this one was cancelled or stopped while
    // it waited): the import asks nothing of the server until it is over.
    if (pace != null && !await _holdForServer(run)) return _settle(run);
    // The claim reads the conditions from a cache that may be as old as the last time the app was
    // in the foreground: read them now, so a batch is not paused for a network that is there.
    await _refreshed();

    // Only the album step is left (a restart found the files linked): no
    // landing folder, plan, upload or link is made again.
    if (albumAdder != null && !await _hasFileWork(id)) {
      await _tally(run);
      _set(run, ImportPhase.sending);
      if (await _albums(run)) return _settle(run);
      return _finish(run);
    }

    _set(run, ImportPhase.preparing);
    final folder = await landing.prepare(id);
    if (!folder.isReady) {
      return _pause(run, folder.reason);
    }
    if (!await _live(run)) return _settle(run);

    _set(run, ImportPhase.planning);
    final plan = await planner.plan(id, cancel: run.token);
    await _count(run);
    if (plan.cancelled || !await _live(run)) return _settle(run);
    if (plan.pausedFor != null) {
      return _pause(run, plan.pausedFor);
    }

    _set(run, ImportPhase.sending);
    if (await _send(run)) return _settle(run);
    if (await _albums(run)) return _settle(run);
    await _finish(run);
  }

  Future<bool> _hasFileWork(String batchId) async =>
      (await queue.items(batchId)).any((i) => _driven.contains(i.state));

  // One pass of the album step over the items that wait for it, from what the
  // queue persisted: the adder reads the album, the acknowledgement, the add
  // key and the asset from the rows and writes the outcome itself, so the
  // engine decides nothing about them. An item that is not due, held or
  // parked is left as it is and [_finish] reports the reason the queue holds.
  // True when the run stopped before the end.
  Future<bool> _albums(_Run run) async {
    final adder = albumAdder;
    if (adder == null) return false;
    pass:
    while (true) {
      final pass = AlbumRun();
      for (final item in await queue.items(run.batchId)) {
        if (!_albumStates.contains(item.state)) continue;
        if (!await _live(run)) return true;
        final before = pace?.refusals;
        final out = await adder.step(
          item.id,
          run: pass,
          wake: true,
          epoch: area.epoch,
          isCurrent: () => _bound && !run.token.isCancelled,
        );
        // An answer that came after the run lost its generation is not counted.
        if (!await _live(run)) return true;
        await _count(run);
        if (_refusedSince(before)) {
          if (!await _holdForServer(run)) return true;
          continue pass;
        }
        // The batch may not send now (held, the session, the network): the rest
        // would only be told the same, and the run pauses with that block's name.
        if ((out.result == AlbumResult.blocked ||
                out.result == AlbumResult.retryLater) &&
            await queue.sendBlockFor(run.batchId) != null) {
          return true;
        }
      }
      return !await _live(run);
    }
  }

  static const _albumStates = {'waiting_asset', 'adding_to_album'};

  // One pass over the items in the order they were shared; true when the run
  // stopped before the end: cancelled, signed out, on a new epoch, or paused
  // because the batch may not send now. An item a step left as it was (a wait,
  // a hold, a block) is picked up by [_finish], with the step's reason.
  Future<bool> _send(_Run run) async {
    final signal = cancellation.signal(run.batchId);
    pass:
    while (true) {
      for (final item in await queue.items(run.batchId)) {
        if (!await _live(run)) return true;
        var state = item.state;
        final before = pace?.refusals;
        if (state == 'uploading') {
          final out = await _upload(run, item.id, signal);
          await _count(run);
          if (out.step == UploadStep.cancelled) return true;
          if (_refusedSince(before)) {
            if (!await _holdForServer(run)) return true;
            continue pass;
          }
          run.note ??= out.reason;
          if (out.step == UploadStep.uploaded ||
              out.step == UploadStep.alreadyPresent) {
            state = 'linking';
            _raise(run, item.id, item.size);
          }
        }
        if (state == 'linking') {
          if (!await _live(run)) return true;
          final out = await linker.link(item.id);
          await _count(run);
          if (_refusedSince(before)) {
            if (!await _holdForServer(run)) return true;
            continue pass;
          }
          run.note ??= out.reason;
        }
      }
      return !await _live(run);
    }
  }

  // Whether the server refused a request since [mark] was read.
  bool _refusedSince(int? mark) => pace != null && pace!.refusals != mark;

  // The server turned a request away for its pace: nothing is asked of it until its wait is over,
  // and the run stays what it was (sending), for there is nothing for the person to do. False when
  // the run was stopped while it waited.
  Future<bool> _holdForServer(_Run run) async {
    final waited = await pace!.waitOut(
      () => _disposed || !_bound || run.token.isCancelled,
    );
    return waited && !_disposed && await _live(run);
  }

  // [_execute], and again for as long as the server turns it away for its pace: the pace's wait is
  // not a failure of the run.
  Future<void> _executeThrough(_Run run) async {
    while (true) {
      final mark = pace?.refusals;
      try {
        return await _execute(run);
      } on RemoteFailure catch (failure) {
        final held = pace;
        if (held == null || failure.kind != RemoteFailureKind.rateLimited) {
          rethrow;
        }
        // A refusal that did not pass through the transport (a fake) is told to the pace here.
        if (held.refusals == mark) held.refused(failure.retryAfter);
        if (!await _holdForServer(run)) return _settle(run);
      }
    }
  }

  // Every stop of a run ends in a phase of its own, whatever stopped it. The
  // run is no longer live: the person cancelled it, the account signed out, or
  // its generation was replaced; whoever did that removes the batch and its
  // staging (the cancellation and sign-out contract), so the row is
  // `cancelled`. Still live: the batch may not send right now (network,
  // session or household), or a call was stopped by a block that has cleared
  // since; it pauses with the block's name, or `interrupted`, and `resume` runs
  // it again.
  Future<void> _settle(_Run run) async {
    if (!await _live(run)) return _set(run, ImportPhase.cancelled);
    final block = await queue.sendBlockFor(run.batchId);
    await _pause(run, block ?? 'interrupted');
  }

  // An upload is a run of requests inside one call. While it runs, a watch
  // looks every [watchEvery] at whether the run is still live and the batch may
  // still send, and stops the upload when not. The granularity is the poll: a
  // request or a chunk may already be on its way when a check sees the stop, and
  // there is no promise of zero further chunks between two checks, only that no
  // new call is started once a check has seen it. One check runs at a time; a
  // check that fails stops the upload too (the step's own outcome decides what
  // the item becomes).
  Future<UploadOutcome> _upload(_Run run, String itemId, Future<void> signal) {
    final lost = Completer<void>();
    var checking = false;
    final watch = Timer.periodic(watchEvery, (_) async {
      if (checking || lost.isCompleted) return;
      checking = true;
      _peak = max(_peak, ++_checking);
      try {
        await beforeCheck?.call();
        if (!await _live(run) ||
            await queue.sendBlockFor(run.batchId) != null) {
          if (!lost.isCompleted) lost.complete();
        }
      } on Object {
        if (!lost.isCompleted) lost.complete();
      } finally {
        _checking--;
        checking = false;
      }
    });
    return uploader
        .upload(
          itemId,
          cancel: Future.any([signal, lost.future]),
          onProgress: (bytes) {
            if (run.phase == ImportPhase.cancelled) return;
            _raise(run, itemId, bytes);
            _events.add(_reading(run));
          },
        )
        .whenComplete(watch.cancel);
  }

  Future<void> _finish(_Run run) async {
    final rows = await queue.items(run.batchId);
    final open = rows.where((r) => !settledStates.contains(r.state)).toList();
    if (open.isEmpty) {
      // Everything is in Files: the staged copies have done their work.
      try {
        await cancellation.deleteStaging(run.batchId);
      } on Exception {
        _cleanupOwed.add(run.batchId);
      }
      _set(run, ImportPhase.done);
      unawaited(_watchLibrary(run));
      return;
    }
    final reason =
        run.note ?? open.map((r) => r.reason).whereType<String>().firstOrNull;
    await _pause(run, reason);
  }

  /// The item states in which an item is finished.
  static const settledStates = {'done', 'skipped'};

  /// A settled item that added nothing: a twin in the share (`skipped`), or a
  /// file the library already held, which is `done` with its asset and no
  /// Files entry of its own. Read from those fields, not from the reason, which
  /// the album step clears; an item whose album step is still open is not
  /// settled and counts as neither.
  static bool isLeftOut(ImportItemRow r) =>
      r.state == 'skipped' ||
      (r.state == 'done' && r.assetId != null && r.fileId == null);

  Future<void> _count(_Run run) async {
    await _tally(run);
    if (run.phase != ImportPhase.cancelled) _events.add(_reading(run));
  }

  // Reads the counts and bytes of the batch into [run], without telling anyone.
  Future<void> _tally(_Run run) async {
    final rows = await queue.items(run.batchId);
    run.total = rows.length;
    run.settled = max(
      run.settled,
      rows.where((r) => settledStates.contains(r.state)).length,
    );
    run.leftOut = max(run.leftOut, rows.where(isLeftOut).length);
    // A share held for its landing folder has a check of its own to run again, whatever its
    // files wait for: its Resume looks at the folder recorded now.
    final owner = await queue.batch(run.batchId);
    final heldForFolder =
        owner?.state == 'held' &&
        ImportQueue.landingFolderHolds.contains(owner?.reason);
    run.onlyFilesWait = !heldForFolder && _onlyFilesWait(rows);
    run.bytesTotal = rows.fold(0, (a, r) => a + r.size);
    for (final r in rows.where(_isUp)) {
      _raise(run, r.id, r.size);
    }
  }

  /// The item's bytes are all up: it is settled, or past the upload (waiting to be linked, for its
  /// asset or for the album), or it already has its Files entry or library asset, held or not.
  static bool _isUp(ImportItemRow r) =>
      settledStates.contains(r.state) ||
      const {'linking', 'waiting_asset', 'adding_to_album'}.contains(r.state) ||
      r.fileId != null ||
      r.assetId != null;

  void _raise(_Run run, String itemId, int bytes) {
    if (bytes > (run.sent[itemId] ?? 0)) run.sent[itemId] = bytes;
  }

  /// The person cancelled [batchId] from its progress row: what runs stops, the
  /// open uploads are aborted and the staged bytes and temp files of this share
  /// are deleted. The next share goes on. When the delete did not work the
  /// bytes still count against the staging budget until [retryCleanup] removes
  /// them.
  Future<CancelReport> cancel(String batchId) async {
    final run = _runs[batchId];
    run?.token.cancel();
    final report = await cancellation.cancelBatch(batchId);
    if (run != null) _stop(run);
    if (report.batchesKept > 0) _cleanupOwed.add(batchId);
    return report;
  }

  void _stop(_Run run) {
    if (run.phase == ImportPhase.cancelled) return;
    run.phase = ImportPhase.cancelled;
    run.pausedFor = null;
    _events.add(_reading(run));
  }

  /// Whether the staged copies of [batchId] are still owed a deletion: its
  /// cancel or its finish could not delete them and [retryCleanup] has not yet.
  /// A progress row shows the retry for as long as this is true.
  bool cleanupOwed(String batchId) => _cleanupOwed.contains(batchId);

  /// Deletes staging a cancel or a finished batch could not delete; the budget
  /// is given back as the bytes go. With [batchId] only that batch's copies are
  /// tried, so a row clears its own debt and no other batch's.
  Future<void> retryCleanup({String? batchId}) async {
    final owed = batchId == null
        ? _cleanupOwed.toList()
        : [if (_cleanupOwed.contains(batchId)) batchId];
    for (final id in owed) {
      try {
        await cancellation.deleteStaging(id);
        _cleanupOwed.remove(id);
        // Whoever draws the debt (the progress row, the tray) hears that it is gone.
        if (_runs[id] case final run?) _events.add(_reading(run));
      } on Exception {
        // Still owed; the next call tries again.
      }
    }
  }

  /// The account signed out: every run stops before another request, then the
  /// account's batches, uploads and staging are removed.
  Future<CancelReport> signOut() async {
    _signedOut = true;
    _stopNetworkWatch();
    _waiting.clear();
    for (final run in _runs.values) {
      run.token.cancel();
    }
    final report = await cancellation.signOut();
    for (final run in _runs.values) {
      _stop(run);
    }
    return report;
  }
}

/// A share paused at the album step: the album it names and whether a file waits for the person's
/// acknowledgement of its audience ("Add anyway" is offered only then).
final class AlbumHold {
  /// A hold on [albumId].
  const AlbumHold({required this.albumId, required this.audience});

  /// The album the share names.
  final String albumId;

  /// Whether a file waits for the audience acknowledgement.
  final bool audience;
}

/// A share paused because its landing folder is shared: whether "Import anyway" may be offered
/// (the check read the whole audience, so there is something the person can acknowledge).
final class FolderHold {
  /// A folder hold.
  const FolderHold({required this.importAnyway, this.seen, this.name});

  /// Whether the whole audience was read.
  final bool importAnyway;

  /// A hash of the audience this hold found: what "Import anyway" must be given back to
  /// acknowledge exactly that. Held in memory only, never shown or logged.
  final String? seen;

  /// The recorded folder's name, to say which folder it is; drawn, never logged.
  final String? name;
}

/// What a folder decision of the person came to.
enum FolderAnswer {
  /// The share goes on.
  done,

  /// Who can see the folder is not what the person was shown: asked again.
  changed,

  /// The folder could not be checked now (the server could not be asked, or may not be read).
  couldNotCheck,

  /// A new private folder cannot be had, because a folder above it is shared.
  parentShared,

  /// The share is not waiting for this decision.
  notNow,
}
