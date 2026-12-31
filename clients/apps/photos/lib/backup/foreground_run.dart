import 'dart:async';
import 'dart:io';

import 'package:stube_core/upload.dart' show PresenceChecked, maxPresenceHashes;

import 'backup_ledger.dart';
import 'backup_policy.dart';
import 'backup_problem.dart' show StorageScope;
import 'backup_run.dart';
import 'backup_sign_in.dart';
import 'backup_stage.dart';
import 'backup_status_reader.dart';
import 'continue_reconciliation.dart' show ContinueRefused;
import 'continued_folder.dart';
import 'covered_library.dart';
import 'existing_device_folders.dart'
    show
        DeviceFolderHashes,
        DeviceFolderHashesRead,
        DeviceFolderHashesUnknown,
        DeviceFoldersProblem;
import 'files_target.dart';
import 'item_tally.dart';
import 'library_scan.dart' show LibraryScanFailed;
import 'library_source.dart';
import 'media_store_content.dart';
import 'run_progress.dart';
import 'since_library_source.dart' show isOnOrAfter;
import 'staged_copies.dart';
import 'staging_sweep.dart';
import 'upload_pipeline.dart';

/// What a run that started reports once it is over.
sealed class ForegroundRunResult {
  const ForegroundRunResult();
}

/// Another run holds the lock: nothing was read, written or sent (a periodic run during a
/// "Back up now" run).
final class RunNotStarted extends ForegroundRunResult {
  /// The lock was taken.
  const RunNotStarted();
}

/// A run that started and ended, with what it did.
final class RunEnded extends ForegroundRunResult {
  /// A finished run; [stopReason] is a fixed code when it stopped early, `null` when it
  /// took everything there was.
  const RunEnded({
    required this.runId,
    required this.uploaded,
    required this.skipped,
    required this.failed,
    required this.alreadyBackedUp,
    required this.bytes,
    required this.stopReason,
    this.storageFull,
    this.retryNotBefore,
  });

  /// The ledger's run row.
  final int runId;

  /// Items made `done` by sending them or by linking content the server already held.
  final int uploaded;

  /// Items the server will never take (a 413).
  final int skipped;

  /// Items that counted a failed attempt.
  final int failed;

  /// Items whose content their Files link already held: kept, nothing sent.
  final int alreadyBackedUp;

  /// Bytes of the items made `done`.
  final int bytes;

  /// Why the run stopped before it was done: `cancelled`, `account-switched`, a refusal of the
  /// policy (`offline`, `roaming`, `waiting-for-wifi`, `waiting-for-charger`, `battery-saver`),
  /// `storage-full`, `waiting-for-space`, `sign-in-required`, `sign-in-refused`, `access-denied`,
  /// `no-library-access`, a folder reason (`backup-folder-shared`, `backup-folder-unverified`,
  /// `backup-folder-deleted`, ...), `files-unreachable` or `error`.
  final String? stopReason;

  /// Set with `storage-full`: which quota is exhausted and when to look again (six hours unless
  /// the Files side said otherwise). The run only reports it; whoever starts the next run
  /// keeps it.
  final StorageFullStop? storageFull;

  /// When the first item this run left waiting may be sent again: the server's `Retry-After`
  /// (or the backoff) of an item that was not retried in this run, because the wait was longer
  /// than [ForegroundRun.maxInRunWait] or the item had waited [ForegroundRun.maxWaits] times.
  /// Nothing keeps it beyond this result: a run that starts earlier asks the server again.
  final DateTime? retryNotBefore;
}

/// A full store, as a run reports it.
final class StorageFullStop {
  /// The full storage of [scope], to be looked at again after [recheckAfter].
  const StorageFullStop(this.scope, this.recheckAfter);

  /// The exhausted quota level.
  final StorageScope scope;

  /// When to look again without being asked.
  final Duration recheckAfter;
}

/// One foreground backup run of one device (mobile-apps D6, "Only one backup run at a time", and
/// D7, D17): the lock, the folder check, then the scan-and-stage pass and the uploads side by
/// side, newest media first, within what the person's policy and the network allow.
///
/// It adds no step of its own. It takes [BackupRun]'s lock (a second run exits at once), asks
/// [verifyFolder] before anything is read or copied (every run asks anew, a resumed one
/// too), lets [stageBackup] copy and hash what is new, and hands each staged item to the
/// [UploadPipeline], which does the check, create, append and link.
///
/// **Order.** The rows the uploader still holds from an earlier run and the items the pass stages
/// meet in one queue, and the next upload is always the newest one that may go now (taken,
/// else modified, latest first). The pass itself reads the library newest first. Staging runs
/// ahead of the uploads by at most [stagedAhead] items, so the staging directory holds a few
/// copies, not the library.
///
/// **Network and policy.** Before every item the run reads the conditions again. A refusal that
/// concerns every resource (offline, roaming, battery saver, the charger, and Wi-Fi only for
/// photos) ends the run at once with that reason; one that concerns a kind of resource (videos on
/// mobile data) only keeps those items in the queue while the others go on. How many items go at
/// once is [maxConcurrentTransfers] of the network read when the item starts: two on Wi-Fi, one
/// on anything that counts as cellular. Videos the policy leaves out are never staged.
///
/// **Progress.** An optional [observer] is told, in order, how the run stands: found and total
/// items (the total stays unknown until the whole library has been read, and for good when it
/// could not be), the items left (known as soon as the library was listed), done, skipped,
/// failed, waiting and active items, bytes and, in the last report, why it stopped. Nothing in a report names an asset.
///
/// **Staging directory.** Once the folder is verified and before anything is staged, the run
/// removes the orphans a dead run left in its own staging directory ([sweepOrphans]); it never
/// enters another directory, a link or a copy the uploader holds.
///
/// **Presence.** Before the next item goes, the items that are ready and have no answer yet
/// are asked about in one request to the server (the distinct hashes, newest first, at most a
/// thousand; whatever is ready now, never waiting for more), and an item the server holds
/// is linked without a check of its own. An answer is used for [presenceMaxAge] and only for
/// the content it was given for. A turn that ends in anything but a link the answer predicted
/// (a lapsed claim, a wait, a failure) or after it sent the content, an item edited since, and
/// a later item with that content ask again. The request is under the same account and the same stop as the uploads. A refusal that holds for every item ends the run
/// as it would for one, the server's `Retry-After` parks the batch's items like any wait, and
/// any other failure leaves every item to ask for itself, as does the rest of the run.
///
/// **Waiting and failing.** A wait the pipeline asks for (`Retry-After`, backoff) parks that item
/// and the others go on; an item that had to wait [maxWaits] times is left for the next run. A
/// full store (507), a signed-out account, a refusal, a pause the Files side asked for and a
/// folder that is shared end the run with their reason; an item that failed counts one attempt
/// and is left for the next run's pass.
///
/// **Continuing a folder.** With [continuedFolder] (mobile-apps 17.2) the run reads the chosen
/// folder's files afresh, every run and so after every restart, under the lock and after the
/// conditions, the storage pause and the folder check (the privacy check) allowed it, and
/// before anything is swept, scanned, copied or sent. A list that is not there (Files unreachable,
/// not verified, the folder shared, changed or the session gone) ends the run with its reason
/// and nothing else happens: the rows an earlier run left are not sent either, because
/// nothing is sent without the list. With the list, [stageBackup] reads and hashes each eligible
/// resource once; a resource the folder holds is adopted (counted in
/// [RunEnded.alreadyBackedUp]) and the others take the ordinary upload path. A device that no
/// longer has that folder, at the start or later, ends the run with `folder-changed` and nothing
/// further is sent. Nothing records that a continued pass finished.
///
/// **Stopping.** Completing [run]'s `cancel` or `accountSwitched` stops the staging pass and the
/// uploads in flight: nothing further is sent, written or copied, every row and copy is kept,
/// and the run ends with `cancelled` or `account-switched`. The lock is released on every ending.
final class ForegroundRun {
  /// A run of [deviceId] over [source] and [ledger].
  ///
  /// [pipeline] and [verifyFolder] must belong to this run: a new `FilesTarget` for each run,
  /// whose `verifyDeviceFolder` is [verifyFolder] and which is the pipeline's linker, so the
  /// folder is checked again whenever a run starts or resumes.
  ForegroundRun({
    required this.ledger,
    required this.deviceId,
    required this.source,
    required this.copies,
    required this.pipeline,
    required this.verifyFolder,
    this.continuedFolder,
    required this.policy,
    this.since,
    this.albums,
    this.sharedAlbums,
    this.stillChosen = _yes,
    this.savedPolicy,
    this.signIn,
    required this.conditions,
    required this.lockFile,
    required this.freeBytes,
    this.stagedAhead = 4,
    this.progressStep = 512 * 1024,
    this.maxWaits = 3,
    this.maxInRunWait = const Duration(minutes: 2),
    this.maxServerWait = const Duration(minutes: 10),
    this.networkWait = Duration.zero,
    this.presenceMaxAge = const Duration(minutes: 10),
    this.presenceBatchLimit = maxPresenceHashes,
    this.sweepOrphans = sweepStagingOrphans,
    this.observer,
    this.lockSteps,
    DateTime Function()? clock,
    Future<void> Function(Duration)? sleep,
  }) : clock = clock ?? DateTime.now,
       sleep = sleep ?? Future<void>.delayed {
    if (copies.deviceId != deviceId || pipeline.deviceId != deviceId) {
      throw ArgumentError(
        'the copies and the pipeline belong to another device',
      );
    }
    if (stagedAhead < 1 ||
        maxWaits < 0 ||
        presenceBatchLimit < 1 ||
        presenceBatchLimit > maxPresenceHashes) {
      throw ArgumentError('bad limits');
    }
  }

  /// The device's ledger.
  final BackupLedger ledger;

  /// The device whose rows these are.
  final String deviceId;

  /// The photo library.
  final LibrarySource source;

  /// Where staged copies are kept (its directory is where `stageBackup` copies to).
  final StagedCopies copies;

  /// The uploader's turn on one item.
  final UploadPipeline pipeline;

  /// The folder check of this run (see the class comment).
  final Future<DeviceFolderResult> Function() verifyFolder;

  /// Reads the files of the folder a continued backup carries on in (see the class comment);
  /// asked once per run. `null` is an ordinary backup.
  final Future<DeviceFolderHashes> Function()? continuedFolder;

  /// What the person allows.
  final BackupPolicy policy;

  /// The first day of the backup, or `null` for all time. What is dated before it
  /// ([libraryDateOf]) is not scanned, staged or sent, and a row an earlier run left for such an
  /// item is not queued and stays as it is.
  final DateTime? since;

  /// The ids of the albums this backup covers, or `null` for all photos.
  final Set<String>? albums;

  /// The ids of the ticked iCloud Shared Albums this backup covers, or `null` for none.
  final Set<String>? sharedAlbums;

  /// Whether what is saved still asks for [albums]; asked before anything new starts.
  final Future<bool> Function() stillChosen;

  /// The policy as saved now, so that rules changed during a run apply from the next item; null
  /// keeps [policy].
  final Future<BackupPolicy?> Function()? savedPolicy;

  /// The watch on the run's requests; a refused sign-in ends the run with [signInRefused].
  final BackupSignIn? signIn;

  static Future<bool> _yes() async => true;

  /// The network and battery now, read before every item.
  final Future<DeviceConditions> Function() conditions;

  /// The lock file shared by every run of the app.
  final File lockFile;

  /// Free bytes of the staging volume.
  final Future<int> Function() freeBytes;

  /// How many staged items may wait for the uploader.
  final int stagedAhead;

  /// How many more bytes of the items under way the server must confirm before the observer is
  /// told again; a report at every chunk would be a flood.
  final int progressStep;

  /// How many times one item may fail to go and be tried again in one run. Waits the server
  /// asks for (`Retry-After`) do not count: [maxServerWait] bounds those.
  final int maxWaits;

  /// How long the server may keep asking the run to wait while nothing goes through, before
  /// the run ends with `server-busy`.
  final Duration maxServerWait;

  /// How long a run the person started waits for a network that is gone (offline, roaming, or
  /// no Wi-Fi where the policy needs it) before it ends. A scheduled run never waits.
  final Duration networkWait;

  /// The longest wait this run sits out for one item. A longer one (a server's long
  /// `Retry-After`) leaves the item for a later run and is reported as
  /// [RunEnded.retryNotBefore], so a foreground run never idles for an hour.
  final Duration maxInRunWait;

  /// How long the server's answer about a hash may stand in for the check of an item. An
  /// answer that says the account holds the content is also not used when its claim lapses
  /// within this time.
  final Duration presenceMaxAge;

  /// How many distinct hashes one presence request carries: the server's limit unless a test
  /// asks for fewer.
  final int presenceBatchLimit;

  /// Removes the copies a dead run left half written; a parameter for tests.
  final Future<StagingSweep> Function(
    Directory directory, {
    required DateTime now,
  })
  sweepOrphans;

  /// Told about the run as it goes: its start, every change of its counts and, last, its end
  /// (see [RunProgress]). Optional; a failing observer never affects the run, and nothing is
  /// reported once the run has ended. A run that does not start ([RunNotStarted]) reports
  /// nothing.
  final RunObserver? observer;

  /// The time, a parameter for tests.
  final DateTime Function() clock;

  /// Waits, a parameter for tests.
  final Future<void> Function(Duration) sleep;

  /// What only the continued run does under the lock (mobile-apps 17.2); `null` for every other
  /// run.
  final RunLockSteps? lockSteps;

  /// Runs once for [origin]; an explicit run ignores battery saver (see [BackupPolicy.decide]).
  Future<ForegroundRunResult> run({
    required RunOrigin origin,
    Future<void>? cancel,
    Future<void>? accountSwitched,
  }) async {
    // The signals are watched from here on, so one that arrives while the lock is awaited, or
    // errors, is seen before any work starts.
    final session = _Session(this, origin, cancel, accountSwitched);
    final lock = await BackupRun.tryStart(lockFile);
    if (lock == null) return const RunNotStarted();
    try {
      final steps = lockSteps;
      // A refusal before any work leaves no run row, and no trace of this run.
      if (steps?.before case final before?) await before();
      final retries = backupRetries.listen((id) {
        if (id == deviceId) session.retried();
      });
      final result = await session.start().whenComplete(retries.cancel);
      if (result is RunEnded && steps?.after != null) {
        await steps!.after!(
          result,
          withVideos: session.withVideos,
          stopped: () => session.signalled,
        );
      }
      return result;
    } finally {
      await lock.finish();
    }
  }
}

/// The two moments of a run that are inside the account's lock and outside its work: before
/// anything was read, written or sent, and after the run ended, before the lock is released.
/// Nothing here takes the lock again; a [before] that throws ends the run before it started
/// (no run row), and an [after] runs only for a run that ended, never for one that threw.
final class RunLockSteps {
  /// Steps for one run; either may be absent.
  const RunLockSteps({this.before, this.after, this.readAgain});

  /// Told which backed-up items the run found to hold another item's file, before it has them
  /// read again.
  final Future<void> Function(Set<String> localIds)? readAgain;

  /// Asked once the lock is held and before the run starts.
  final Future<void> Function()? before;

  /// Given the result of the run that just ended and whether videos were part of its scan
  /// (they are not when the policy leaves them out, nor when the network does not take them),
  /// asked with the lock still held. `stopped` answers, live, whether the caller cancelled or the
  /// account switched at any time, also after the run ended: its own stop reason is fixed by then. It must not throw: the run's result is returned as it is.
  final Future<void> Function(
    RunEnded ended, {
    required bool withVideos,
    required bool Function() stopped,
  })?
  after;
}

final class _Item {
  _Item(this.row, {this.fresh = false})
    : key = AssetKey(
        deviceId: row.deviceId,
        localId: row.localId,
        resource: row.resource,
      );

  final AssetRow row;
  final AssetKey key;

  /// Staged by this run's pass (an earlier run's leftover row is not).
  final bool fresh;
  var waits = 0;
  DateTime? notBefore;

  int get order => row.takenAt ?? row.modifiedAt;
}

final class _Stopped implements Exception {
  const _Stopped();
}

/// Lets a waiter be woken by whoever changes the state it waits for.
final class _Wake {
  var _next = Completer<void>();

  Future<void> get next => _next.future;

  void wake() {
    final done = _next;
    _next = Completer<void>();
    done.complete();
  }
}

final class _Session {
  _Session(this.run, this.origin, this.cancel, this.accountSwitched) {
    unawaited(
      cancel?.then(
        (_) {
          _signalled = true;
          _stopWith('cancelled');
        },
        onError: (Object _) {
          _signalled = true;
          _stopWith('cancelled');
        },
      ),
    );
    unawaited(
      accountSwitched?.then(
        (_) {
          _signalled = true;
          _stopWith('account-switched');
        },
        onError: (Object _) {
          _signalled = true;
          _stopWith('account-switched');
        },
      ),
    );
  }

  // Whether the caller cancelled, or the account switched, at any time so far: unlike the
  // run's stop reason, which the first cause fixes, it keeps answering after the run ended.
  var _signalled = false;

  bool get signalled => _signalled;

  final ForegroundRun run;
  final RunOrigin origin;
  final Future<void>? cancel;
  final Future<void>? accountSwitched;

  // Completes when the run is over, however it ends: the staging pass and the uploads in
  // flight stop on it.
  final _halt = Completer<void>();
  final _wake = _Wake();
  final _queue = <_Item>[];

  // The items this run's pass staged and the uploads have not finished with: what holds the
  // pass back. Leftover rows of an earlier run do not, so a new photo is staged at once.
  final _held = <_Item>{};

  // The system's background session holds as much as it takes: the run stages no more.
  var _systemFull = false;
  final _active = <Future<void>>{};
  var _producerDone = false;
  String? _reason;
  String? _stageReason;
  StorageFullStop? _storage;
  var _paused = false;
  final _left = <(_Item, DateTime)>[];
  Object? _error;
  StackTrace? _errorStack;

  // What the server said about each hash, and when; batching stops for the run when it could
  // not be answered.
  final _known = <String, (PresenceChecked, DateTime)>{};
  var _batching = true;

  // What the observer is told. An item is one entry here from the moment the run takes it in
  // charge, under the content it has then (a replaced one is another entry), so no retry, wait
  // or second worker can count it twice.
  RunObserver? _observer;
  var _runId = 0;
  DateTime? _startedAt;
  final _saved = <String>[];
  RunProgress? _last;
  var _discovered = false;
  // Only kept while there is an observer, and kept as counters, so a report costs the same
  // however many items the run has taken in charge.
  final _planned = <(AssetKey, AssetGeneration?), int?>{};
  // How many planned parts each item has.
  final _plannedItems = <String, int>{};
  var _plannedBytes = 0;
  var _plannedUnknownSizes = 0;
  final _parked = <AssetKey, _Item>{};

  // The resources that still have a turn in this run, with the item that has it once one is
  // queued, and those whose turn is over, however it ended. The library is listed before anything
  // is read, so what is left is known long before the pass is over.
  final _open = <AssetKey, _Item?>{};
  // The same turns by item: what the run says of itself counts these.
  final _tally = ItemTally();
  var _listed = false;

  var _uploaded = 0;
  var _skipped = 0;
  var _failed = 0;
  var _already = 0;
  var _bytes = 0;

  // Bytes the server confirmed of each item under way, and what the last report said of them: a
  // report is made when they moved by a step, not at every chunk.
  final _underWay = <_Item, int>{};
  var _underWayReported = 0;

  bool get _halted => _halt.isCompleted;

  void _release() {
    if (!_halt.isCompleted) _halt.complete();
    _wake.wake();
  }

  void _stopWith(String reason) {
    _reason ??= reason;
    _release();
  }

  void _watchSignIn() {
    final signIn = run.signIn;
    if (signIn == null) return;
    if (signIn.refused) return _stopWith(signInRefused);
    unawaited(signIn.whenRefused.then((_) => _stopWith(signInRefused)));
  }

  Future<ForegroundRunResult> start() async {
    final startedAt = run.clock();
    final id = await run.ledger.startRun(trigger: origin.name, at: startedAt);
    _startedAt = startedAt;
    _runId = id;
    _observer = run.observer;
    _emit();
    Future<void>? producer;
    try {
      if (_observer != null) await _standingAgainst();
      // Nothing reaches Files, the library or the network before the conditions allow it and
      // no signal has come: the conditions first, then the folder, each followed by a look at
      // the signals.
      await _dropUnticked();
      _watchSignIn();
      if (!_halted) await _gate();
      if (!_halted) await _storagePause();
      if (!_halted) await _verify();
      if (!_halted) await _readContinuedFolder();
      if (!_halted) await _sweep();
      if (!_halted) {
        await _loadLeftovers();
        producer = _produce();
        await _dispatch();
      }
    } on Object catch (error, stack) {
      _fail(error, stack);
    }
    _release();
    // However the end goes, a run that started reports one last thing: how it ended, or that
    // it ended in an error, and the first error is the one that propagates.
    String? reason;
    DateTime? retryNotBefore;
    Object? endError;
    StackTrace? endStack;
    var rowClosed = false;
    try {
      await producer;
      await Future.wait(_active.toList());
      retryNotBefore = await _earliestLeft();
      // Whatever the refusal looked like where it was met, it is why the run stopped.
      reason =
          (run.signIn?.refused ?? false ? signInRefused : null) ??
          _reason ??
          _stageReason ??
          // The pass ended because the system takes no more: not everything was looked at.
          (_systemFull ? 'system-full' : null) ??
          (_serverBusy && retryNotBefore != null ? 'server-busy' : null);
      rowClosed = true;
      await run.ledger.endRun(
        id,
        at: run.clock(),
        uploaded: _uploaded,
        skipped: _skipped,
        failed: _failed,
        bytes: _bytes,
        stopReason: reason,
      );
    } on Object catch (error, stack) {
      endError = error;
      endStack = stack;
    }
    final error = _error ?? endError;
    if (error != null) {
      if (!rowClosed) {
        // The end could not even be worked out: close the row as an error if it can be.
        try {
          await run.ledger.endRun(
            id,
            at: run.clock(),
            uploaded: _uploaded,
            skipped: _skipped,
            failed: _failed,
            bytes: _bytes,
            stopReason: 'error',
          );
        } on Object {
          // The row stays open; the error below is the one that matters.
        }
      }
      _emit(stopReason: 'error', last: true);
      Error.throwWithStackTrace(
        error,
        _error != null ? _errorStack! : endStack!,
      );
    }
    _emit(stopReason: reason, last: true);
    return RunEnded(
      runId: id,
      uploaded: _uploaded,
      skipped: _skipped,
      failed: _failed,
      alreadyBackedUp: _already,
      bytes: _bytes,
      stopReason: reason,
      storageFull: reason == 'storage-full' ? _storage : null,
      retryNotBefore: retryNotBefore,
    );
  }

  void retried() {
    _tally.retried();
    _emit();
  }

  void _fail(Object error, StackTrace stack) {
    _error ??= error;
    _errorStack ??= stack;
    _stopWith('error');
  }

  // The continued folder's files, read under the lock once the gates allowed the run. A server
  // that asks to wait is waited for, then the list is read again; anything else but a whole
  // list ends the run with its reason before a resource is read.
  Future<void> _readContinuedFolder() async {
    final read = run.continuedFolder;
    if (read == null) return;
    while (true) {
      final answer = await read();
      switch (answer) {
        case DeviceFolderHashesRead(:final folder, :final entries):
          _continued = ContinuedFolder(
            folderId: folder.id,
            knownFile: (blake3) async {
              final file = entries[blake3];
              return file == null
                  ? null
                  : KnownFile(fileId: file.id, name: file.name);
            },
          );
          return;
        case DeviceFolderHashesUnknown(:final problem, :final wait):
          if (wait != null) {
            if (_halted || !await _sitOut(wait)) return;
            continue;
          }
          return _stopWith(switch (problem) {
            DeviceFoldersProblem.unavailable => 'files-unreachable',
            DeviceFoldersProblem.unverified => 'backup-folder-unverified',
            DeviceFoldersProblem.shared => 'backup-folder-shared',
            DeviceFoldersProblem.changed => 'folder-changed',
            DeviceFoldersProblem.sessionChanged => 'account-switched',
          });
      }
    }
  }

  // The folder check, asked again while the server asks to wait.
  Future<void> _verify() async {
    while (true) {
      final folder = await run.verifyFolder();
      if (_halted) return;
      switch (folder) {
        case DeviceFolderDone():
          _serverAnswered();
          return;
        case DeviceFolderBlocked(:final reason):
          return _stopWith(reason);
        case DeviceFolderLater(:final wait, :final unreachable):
          if (unreachable && _waitsForServer) {
            if (!await _sitOutServer()) return;
            continue;
          }
          if (wait == null) return _stopWith('files-unreachable');
          if (!await _sitOut(wait)) return;
      }
    }
  }

  // A wait the server asked for before any item's turn, within the same limits as an item's
  // request. False if the run is over instead: too long a wait, or a signal during it.
  Future<bool> _sitOut(Duration asked) async {
    final wait = _atLeastASecond(asked);
    final now = run.clock();
    if (wait > run.maxInRunWait || _overBudget(now, now.add(wait))) {
      _stopWith('server-busy');
      return false;
    }
    await Future.any([run.sleep(wait), _halt.future]);
    return !_halted;
  }

  // Under the lock, before anything is staged, the copies a dead run left half written (named
  // as `stageResource` names them, a day without a write) are removed from this run's own
  // staging directory. Copies the uploader accepted end in `.staged`, so the sweep cannot
  // take them and needs no list of them; no other run writes here while this one holds the
  // lock. A failed or throwing cleanup is housekeeping, never a reason to stop the backup.
  Future<void> _sweep() async {
    try {
      await run.sweepOrphans(run.copies.directory, now: run.clock());
    } on Object {
      // The next run tries again.
    }
  }

  // A full store the server reported earlier holds a scheduled run until its recheck time;
  // a run the person asked for tries once more (and renews the pause if the answer is the same).
  // A pause past its time is over: the store is looked at again.
  Future<void> _storagePause() async {
    final pause = await run.ledger.storagePause(run.deviceId);
    if (_halted || pause == null) return;
    final now = run.clock();
    if (!now.isBefore(pause.recheckAt)) {
      await run.ledger.clearStoragePause(run.deviceId);
      return;
    }
    if (origin == RunOrigin.scheduled) {
      _storage = StorageFullStop(pause.scope, pause.recheckAt.difference(now));
      return _stopWith('storage-full');
    }
    _paused = true;
  }

  // What waits for a shared album that is no longer ticked goes before anything else happens,
  // also when the choice was saved and its rows could not be dropped then.
  Future<void> _dropUnticked() async {
    final dropped = await run.ledger.dropUnticked(
      run.deviceId,
      ticked: run.sharedAlbums,
    );
    for (final row in dropped) {
      final blake3 = row.blake3;
      if (blake3 == null) continue;
      await run.copies.discard(
        AssetKey(
          deviceId: run.deviceId,
          localId: row.localId,
          resource: row.resource,
        ),
        blake3,
      );
    }
  }

  // An item with a part that has failed or is too large is not done when its other part is:
  // the run's count stands as the Backup screen does.
  Future<void> _standingAgainst() async {
    final List<AssetRow> rows;
    try {
      rows = await run.ledger.partsStandingAgainst(
        run.deviceId,
        includeVideos: _policy.includeVideos,
      );
    } on LedgerReadFailed {
      return; // Only what the run shows depends on it.
    }
    for (final row in rows) {
      _tally.stands(
        row.localId,
        row.resource,
        row.status == 'failed' ? PartEnd.failed : PartEnd.skipped,
      );
    }
  }

  // The rows an earlier run left. One the server asked to wait for is not sent before its time,
  // however many runs came between; the others go on. A wait too long to sit out is left for a
  // later run and reported.
  Future<void> _loadLeftovers() async {
    final now = run.clock();
    final rows = await run.ledger.uploadQueue(run.deviceId);
    final Set<String>? picked;
    try {
      picked = run.albums == null || rows.isEmpty
          ? null
          : await assetsOfAlbums(
              run.source,
              run.albums!,
              sharedAlbums: run.sharedAlbums,
            );
    } on LibraryPlatformFailed {
      return _stopWith('library-scan-failed');
    }
    for (final row in rows) {
      // Outside the range or the albums of this backup: not this run's work, and not touched.
      final dated = row.takenAt ?? row.modifiedAt;
      if (!isOnOrAfter(run.since, dated)) continue;
      if (picked != null && !picked.contains(row.localId)) continue;
      // One with a Files link is kept as a row, and not sent either.
      if (fromUntickedAlbum(row, run.sharedAlbums)) continue;
      final item = _Item(row);
      final at = row.retryNotBefore;
      final deadline = at == null
          ? null
          : DateTime.fromMillisecondsSinceEpoch(at, isUtc: true);
      _plan(item);
      _takeTurn(item);
      if (deadline != null && deadline.isAfter(now)) {
        _setParked(item);
        if (deadline.difference(now) > run.maxInRunWait) {
          // Only the server asks for a wait that long.
          _serverBusy = true;
          _leave(item, deadline);
          _endTurn(item);
          continue;
        }
        item.notBefore = deadline;
      }
      _queue.add(item);
    }
    _emit();
  }

  // A refusal that holds for every resource ends the run before anything is copied.
  Future<void> _gate() async {
    final conditions = await run.conditions();
    if (_halted) return;
    final reason = _reasonOf(
      _policy.decide('photo', conditions, origin: origin),
    );
    if (reason != null) return _stopWith(reason);
    _withVideos =
        _policy.decide('video', conditions, origin: origin) ==
        BackupDecision.proceed;
  }

  static String? _reasonOf(BackupDecision decision) => switch (decision) {
    BackupDecision.proceed => null,
    BackupDecision.videosOff => 'videos-off',
    BackupDecision.batterySaver => 'battery-saver',
    BackupDecision.waitingForCharger => 'waiting-for-charger',
    BackupDecision.waitingForWifi => 'waiting-for-wifi',
    BackupDecision.roaming => 'roaming',
    BackupDecision.offline => 'offline',
  };

  // An iPhone may fetch an original from iCloud to read it, so the network rule holds here too.
  Future<bool> _mayRead(String resource) async {
    while (true) {
      final conditions = await run.conditions();
      final all = _policy.decide('photo', conditions, origin: origin);
      if (_networkLost(all) && await _sitOutNetwork(all)) continue;
      return _policy.decide(resource, conditions, origin: origin) ==
          BackupDecision.proceed;
    }
  }

  static const _networkPoll = Duration(seconds: 3);

  // What the run waits out now, and for how long it has: one wait, shared by the pass and the
  // uploads, and counted afresh after each return of the network.
  String? _holding;
  var _networkWaited = Duration.zero;
  Future<void>? _networkTick;

  // Whether [all], the decision that holds for every resource, is a lost network. With the
  // network there, the next loss has its full time again. Answered at once, so a run with a
  // network takes no extra turn of the event loop for it.
  bool _networkLost(BackupDecision all) {
    final lost =
        all == BackupDecision.offline ||
        all == BackupDecision.roaming ||
        all == BackupDecision.waitingForWifi;
    if (!lost) {
      _networkWaited = Duration.zero;
      if (_holding != null && _holding != _serverHold) {
        _holding = null;
        _emit();
      }
    }
    // The network's own wait takes over; the server gets its full time again after it.
    if (lost) _silentSince = null;
    return lost;
  }

  static const _serverHold = 'server-unreachable';

  // Since when the server has not answered, while the run waits for it as a whole.
  DateTime? _silentSince;
  Future<bool>? _probe;

  bool get _waitsForServer =>
      origin == RunOrigin.explicit && run.networkWait > Duration.zero;

  // Whether the server gives no answer about [hash] either: the failure of a transfer is then
  // the server's and not the item's. One question at a time, shared by the transfers.
  Future<bool> _serverSilent(String hash) =>
      _probe ??= _ask(hash).whenComplete(() => _probe = null);

  Future<bool> _ask(String hash) async {
    final outcome = await run.pipeline.checkPresence([
      hash,
    ], cancel: _halt.future);
    return outcome is PresenceUnknown && outcome.unreachable;
  }

  void _serverAnswered() {
    if (_silentSince == null) return;
    _silentSince = null;
    _holding = null;
    _emit();
  }

  // Sits out a moment of a server that does not answer. False when the run is over instead:
  // it stayed away too long, or a signal came.
  Future<bool> _sitOutServer() async {
    final since = _silentSince ??= run.clock();
    if (_holding != _serverHold) {
      _holding = _serverHold;
      _emit();
    }
    if (run.clock().difference(since) >= run.networkWait) {
      _stopWith(_serverHold);
      return false;
    }
    await Future.any([run.sleep(_networkPoll), _halt.future]);
    return !_halted;
  }

  // True when a moment of the lost network [all] has been sat out, so the caller looks again.
  Future<bool> _sitOutNetwork(BackupDecision all) async {
    final sits =
        !_halted &&
        origin == RunOrigin.explicit &&
        _networkWaited < run.networkWait;
    final holding = sits ? _reasonOf(all) : null;
    if (holding != _holding) {
      _holding = holding;
      _emit();
    }
    if (!sits) return false;
    await (_networkTick ??= Future.any([run.sleep(_networkPoll), _halt.future])
        .whenComplete(() {
          _networkWaited += _networkPoll;
          _networkTick = null;
        }));
    return !_halted;
  }

  // Videos that cannot go now (left out, or mobile data for photos only) are not staged: they
  // would fill the lookahead and hold the photos behind them back. A later run takes them.
  var _withVideos = true;

  // The rules as last read: a change applies from the next item on.
  late var _policy = run.policy;

  /// Whether the scan of this run took videos in.
  bool get withVideos => _withVideos;

  // What the folder a continued backup carries on in holds, once it was read.
  ContinuedFolder? _continued;

  Future<void> _produce() async {
    final shared = run.sharedAlbums;
    var sharedUnlisted = false;
    try {
      final ranged = coveredLibrary(
        run.source,
        since: run.since,
        albums: run.albums,
        sharedAlbums: shared,
        onSharedUnlisted: () => sharedUnlisted = true,
      );
      final outcome = await stageBackup(
        source: _CheckedBeforeOpen(
          _withVideos ? ranged : _WithoutVideos(ranged),
          _mayRead,
        ),
        ledger: run.ledger,
        deviceId: run.deviceId,
        directory: run.copies.directory,
        freeBytes: run.freeBytes,
        cancel: _halt.future,
        continued: _continued,
        covers: (row) => listingWouldHave(
          row,
          includeVideos: _withVideos,
          since: run.since,
          sharedUnlisted: sharedUnlisted,
        ),
        sharedStillThere: shared == null
            ? null
            : () => assetsStillShared(run.source, shared),
        // "Back up now" does not sit out a shared item's wait.
        retrySharedNow: origin == RunOrigin.explicit,
        clock: run.clock,
        onReadAgain: run.lockSteps?.readAgain,
        onStaged: (item) async {
          await _room();
          await run.copies.accept(item);
        },
        onCounted: (due) {
          if (_observer == null) return;
          for (final key in due) {
            _open.putIfAbsent(key, () => null);
            _tally.open(key.localId, key.resource);
          }
          _listed = true;
          _emit();
        },
        onPassed: (key, counts) {
          final already = counts.alreadyBackedUp + counts.adopted;
          _pass(key, already > _already ? PartEnd.already : PartEnd.left);
          _already = already;
          _emit();
        },
        onFailed: (key) => _pass(key, PartEnd.failed),
        onUploading: (key) async {
          final row = await run.ledger.asset(key);
          if (row != null) {
            // A row staged again replaces what an earlier run queued for the same key: that
            // item is for content that is gone, and its wait (if any) is not this one's.
            for (final old in _queue.where((i) => i.key == key).toList()) {
              _drop(old);
            }
            // One left for a later run (a long wait) is not this run's work either.
            final left = _parked[key];
            if (left != null) {
              _unplan(left);
              _unpark(left);
            }
            final item = _Item(row, fresh: true);
            _held.add(item);
            _queue.add(item);
            _plan(item);
            _takeTurn(item);
            _emit();
          }
          _wake.wake();
        },
      );
      switch (outcome) {
        case StageNoAccess():
          _stageReason ??= 'no-library-access';
        case StageFinished(:final counts):
          _already = counts.alreadyBackedUp + counts.adopted;
          _discovered = true;
          // Counted, and gone from the library before their turn came.
          for (final key in [
            for (final MapEntry(:key, :value) in _open.entries)
              if (value == null) key,
          ]) {
            _pass(key);
          }
          // An album that could not be listed is not backed up either.
          if (sharedUnlisted) _stageReason ??= 'waiting-for-original';
          if (counts.waitingForOriginal > 0) {
            // Pressing again never helps a missing permission, so it has its own words.
            _stageReason ??=
                counts.waitingForLocation == counts.waitingForOriginal
                ? 'waiting-for-location'
                : 'waiting-for-original';
          }
          _emit();
        case StageStopped(:final reason, :final counts):
          _already = counts.alreadyBackedUp + counts.adopted;
          switch (reason) {
            case StageStopReason.waitingForSpace:
              _stageReason ??= 'waiting-for-space';
            case StageStopReason.cannotOpen:
              _stageReason ??= 'cannot-open';
            case StageStopReason.cancelled:
              break;
          }
      }
    } on _Stopped {
      // The run ended while an item waited for room; its copy was discarded and its row
      // released by the pass.
    } on ContinueRefused {
      // The device no longer has the folder the list was read from: whatever was staged for it
      // is not sent, and the pass left its row and copy as they were.
      _stopWith('folder-changed');
    } on LibraryScanFailed {
      _stageReason ??= 'library-scan-failed';
    } on Object catch (error, stack) {
      _fail(error, stack);
    } finally {
      // Without a listing, what an earlier run left is all there is.
      _producerDone = true;
      _emit();
      _wake.wake();
    }
  }

  // Staging stays a few items ahead of the uploads, so the directory holds those, not the
  // library.
  Future<void> _room() async {
    while (!_halted && !_systemFull && _held.length >= run.stagedAhead) {
      await _wake.next;
    }
    if (_halted || _systemFull) throw const _Stopped();
  }

  Future<void> _dispatch() async {
    while (!_halted) {
      final next = _wake.next;
      final conditions = await run.conditions();
      if (_halted) return;
      if (!await run.stillChosen()) return _stopWith('choice-changed');
      _policy = await run.savedPolicy?.call() ?? _policy;
      if (_halted) return;
      final all = _policy.decide('photo', conditions, origin: origin);
      // With nothing left to send, a network that goes now costs nobody a wait.
      final left = !_producerDone || _queue.isNotEmpty || _active.isNotEmpty;
      if (_networkLost(all) && left && await _sitOutNetwork(all)) continue;
      if (_halted) return;
      final everything = _reasonOf(all);
      if (everything != null) return _stopWith(everything);
      if (_silentSince != null) {
        // Nothing new starts until the server answers about one of the items left.
        final hash = [for (final item in _queue) ?item.row.generation?.blake3]
            .firstOrNull;
        if (hash == null) {
          if (_active.isEmpty && _producerDone) {
            _serverAnswered();
          } else {
            await next;
          }
          continue;
        }
        if (!await _sitOutServer()) return;
        if (!await _serverSilent(hash)) _serverAnswered();
        continue;
      }

      final now = run.clock();
      final ready = <_Item>[];
      final blocked = <(_Item, BackupDecision)>[];
      DateTime? earliest;
      for (final item in List.of(_queue)) {
        final at = item.notBefore;
        if (at != null && at.isAfter(now)) {
          if (earliest == null || at.isBefore(earliest)) earliest = at;
          continue;
        }
        final decision = _policy.decide(
          item.row.resource,
          conditions,
          origin: origin,
        );
        switch (decision) {
          case BackupDecision.proceed:
            ready.add(item);
          case BackupDecision.videosOff:
            // Left for a run that includes videos: its row and copy are kept.
            _drop(item);
          case _:
            blocked.add((item, decision));
        }
      }
      ready.sort(
        (a, b) => b.order != a.order
            ? b.order.compareTo(a.order)
            : a.key.localId.compareTo(b.key.localId),
      );
      final limit = maxConcurrentTransfers(conditions.network);
      // The first upload waits for the pass to fill its lookahead (or finish), so a photo taken
      // since the last run is chosen before the rows an earlier run left.
      final filled = _producerDone || _held.length >= run.stagedAhead;
      if (!filled && _active.isEmpty) {
        await next;
        continue;
      }
      if (_active.length < limit && ready.isNotEmpty) {
        if (await _askPresence(ready)) continue;
        _start(ready.first);
        continue;
      }
      if (_active.isNotEmpty) {
        await next;
        continue;
      }
      if (ready.isEmpty && blocked.isNotEmpty) {
        // Nothing may go now. More may still be staged that can, unless staging is full.
        if (_producerDone || _held.length >= run.stagedAhead) {
          return _stopWith(_reasonOf(blocked.first.$2) ?? 'waiting-for-wifi');
        }
        await next;
        continue;
      }
      if (_queue.isEmpty) {
        if (_producerDone) return;
        await next;
        continue;
      }
      // Only items parked for a wait remain: until the first is due.
      await Future.any([
        run.sleep(earliest!.difference(now)),
        _halt.future,
        next,
      ]);
    }
  }

  // The distinct hashes of the items among [ready] (newest first) that need the server's
  // answer: an uploading item that has none, or an outdated one.
  Set<String> _unanswered(List<_Item> ready) {
    final hashes = <String>{};
    final now = run.clock();
    for (final item in ready) {
      final hash = item.row.generation?.blake3;
      if (hash == null || item.row.status != 'uploading') continue;
      final known = _known[hash];
      if (known != null && now.difference(known.$2) <= run.presenceMaxAge) {
        continue;
      }
      hashes.add(hash);
      if (hashes.length == run.presenceBatchLimit) break;
    }
    return hashes;
  }

  // One request for what the next item and the others ready now need to know. True when it
  // was made (the queue is looked at again), false when the next item can go as it is.
  Future<bool> _askPresence(List<_Item> ready) async {
    if (!_batching) return false;
    final hashes = _unanswered(ready);
    final first = ready.first.row.generation?.blake3;
    if (first == null || !hashes.contains(first)) return false;
    final outcome = await run.pipeline.checkPresence(
      hashes,
      cancel: _halt.future,
    );
    if (_halted) return true;
    switch (outcome) {
      case PresenceKnown(:final answer):
        final at = run.clock();
        for (final hash in hashes) {
          _known[hash] = (answer, at);
        }
      case PresenceUnknown(:final unreachable):
        if (unreachable && _waitsForServer) {
          _silentSince ??= run.clock();
        } else {
          _batching = false;
        }
      case PresenceBlocked(:final outcome):
        _batching = false;
        switch (outcome) {
          case ItemSignInRequired():
            _stopWith('sign-in-required');
          case ItemAccessDenied():
            _stopWith('access-denied');
          case ItemWaiting(:final wait, :final askedByServer):
            // The server only asked to wait: the next batch is asked as one again.
            _batching = true;
            final asked = run.clock();
            for (final item in ready) {
              final hash = item.row.generation?.blake3;
              if (hash != null && hashes.contains(hash)) {
                await _park(
                  item,
                  wait,
                  askedByServer: askedByServer,
                  now: asked,
                  transfers: 0,
                );
              }
            }
            _emit();
          case _:
            break;
        }
    }
    return true;
  }

  // The answer to hand an item's turn: for its content only, still current, and not about a
  // claim that is about to lapse.
  PresenceChecked? _presenceFor(_Item item) {
    final hash = item.row.generation?.blake3;
    final known = hash == null ? null : _known[hash];
    if (known == null) return null;
    final now = run.clock();
    if (now.difference(known.$2) > run.presenceMaxAge) return null;
    final until = known.$1.present[hash];
    if (until != null && !until.isAfter(now.add(run.presenceMaxAge))) {
      return null;
    }
    return known.$1;
  }

  // The writes of the storage pause, one after the other, so a renewal and a clear that were
  // asked for in one order are made in that order.
  var _pauseWrites = Future<void>.value();

  Future<void> _writePause(Future<void> Function() write) {
    final next = _pauseWrites.then((_) => write());
    _pauseWrites = next.then((_) {}, onError: (Object _) {});
    return next;
  }

  // An item leaves the queue for good (or for a later run): whoever waits for room is told.
  void _drop(_Item item) {
    _queue.remove(item);
    _unplan(item);
    _unpark(item);
    _endTurn(item);
    if (_held.remove(item)) _wake.wake();
  }

  void _leave(_Item item, DateTime notBefore) => _left.add((item, notBefore));

  // The earliest time a left item may be sent, for the items whose row still holds exactly that
  // wait: one that was edited, finished or released meanwhile is not waiting for anything.
  Future<DateTime?> _earliestLeft() async {
    DateTime? first;
    for (final (item, at) in _left) {
      final row = await run.ledger.asset(item.key);
      if (row == null ||
          row.generation != item.row.generation ||
          (row.status != 'uploading' && row.status != 'linking')) {
        // Replaced, released or finished meanwhile: not this run's work any more.
        _unplan(item);
        _unpark(item);
        continue;
      }
      if (row.retryNotBefore != at.millisecondsSinceEpoch) {
        // Still its work, but no longer waiting for that time.
        _unpark(item);
        continue;
      }
      if (first == null || at.isBefore(first)) first = at;
    }
    return first;
  }

  // How long the server has had the run waiting with nothing going through, and until when
  // the waits counted so far reach, so that waits that overlap count once.
  var _waited = Duration.zero;
  DateTime? _waitedUntil;
  // Whether an item was left behind because the server was busy.
  var _serverBusy = false;

  static Duration _atLeastASecond(Duration wait) =>
      wait < const Duration(seconds: 1) ? const Duration(seconds: 1) : wait;

  // Counts a short wait the server asked for, from [now] until [at]: true when it would take
  // the waiting past [ForegroundRun.maxServerWait], and then it is not counted.
  bool _overBudget(DateTime now, DateTime at) {
    final counted = _waitedUntil;
    final from = counted != null && counted.isAfter(now) ? counted : now;
    final added = at.isAfter(from) ? at.difference(from) : Duration.zero;
    if (_waited + added > run.maxServerWait) return true;
    _waited += added;
    if (added > Duration.zero) _waitedUntil = at;
    return false;
  }

  // Parks [item] for [wait]: kept in the ledger first, so a run that ends or dies before the
  // wait is over leaves it for the next one. A row that was replaced or finished meanwhile
  // takes no wait, and then the item is not waiting for anything: it is dropped. A wait the
  // server asked for is sat out again and again, up to [ForegroundRun.maxServerWait]; the
  // app's own retries are counted against [ForegroundRun.maxWaits]. Past these limits the
  // item is left for a later run.
  // [now] is when the server asked, the same for all items of one answer. [transfers] is how
  // many transfers may be under way and the run still end for a busy server: an item's own
  // turn is one, a batch check is none.
  Future<void> _park(
    _Item item,
    Duration wait, {
    required bool askedByServer,
    DateTime? now,
    int transfers = 1,
  }) async {
    _queue.remove(item);
    now ??= run.clock();
    // "Retry-After: 0" must not spin.
    if (askedByServer) wait = _atLeastASecond(wait);
    final at = now.add(wait);
    final generation = item.row.generation;
    final kept =
        generation != null &&
        await run.ledger.deferItem(item.key, at, ifGeneration: generation);
    if (!kept) {
      _unplan(item);
      _endTurn(item);
      if (_held.remove(item)) _wake.wake();
      return;
    }
    _setParked(item);
    final short = wait <= run.maxInRunWait;
    var tooBusy = false;
    if (askedByServer) {
      // A transfer still under way may be the one that shows the server is taking again.
      tooBusy = short && _overBudget(now, at) && _active.length <= transfers;
      if (!short || tooBusy) _serverBusy = true;
    }
    if (short && (askedByServer ? !tooBusy : ++item.waits <= run.maxWaits)) {
      item.notBefore = at;
      _queue.add(item);
      return;
    }
    _leave(item, at);
    _endTurn(item);
    if (tooBusy) _stopWith('server-busy');
    if (_held.remove(item)) _wake.wake();
  }

  (AssetKey, AssetGeneration?) _identity(_Item item) =>
      (item.key, item.row.generation);

  void _plan(_Item item) {
    if (_observer == null) return;
    final id = _identity(item);
    if (_planned.containsKey(id)) _unplan(item);
    final size = item.row.size;
    _planned[id] = size;
    _plannedItems.update(item.key.localId, (n) => n + 1, ifAbsent: () => 1);
    if (size == null) {
      _plannedUnknownSizes++;
    } else {
      _plannedBytes += size;
    }
  }

  void _unplan(_Item item) {
    if (_observer == null) return;
    final id = _identity(item);
    if (!_planned.containsKey(id)) return;
    final size = _planned.remove(id);
    final parts = _plannedItems.update(item.key.localId, (n) => n - 1);
    if (parts == 0) _plannedItems.remove(item.key.localId);
    if (size == null) {
      _plannedUnknownSizes--;
    } else {
      _plannedBytes -= size;
    }
  }

  void _takeTurn(_Item item) {
    if (_observer == null) return;
    _open[item.key] = item;
    _tally.open(item.key.localId, item.key.resource);
  }

  // An item that was replaced meanwhile does not end the turn of the one that replaced it.
  void _endTurn(_Item item, [PartEnd end = PartEnd.left]) {
    if (identical(_open[item.key], item)) _close(item.key, end);
  }

  void _pass(AssetKey key, [PartEnd end = PartEnd.left]) {
    if (_open.containsKey(key) && _open[key] == null) _close(key, end);
  }

  void _close(AssetKey key, PartEnd end) {
    _open.remove(key);
    final before = _tally.ended(PartEnd.uploaded);
    _tally.close(key.localId, key.resource, end);
    if (_tally.ended(PartEnd.uploaded) == before) return;
    _saved
      ..remove(key.localId)
      ..insert(0, key.localId);
    if (_saved.length > 3) _saved.removeLast();
  }

  // Whether nothing moves until the server's wait for one of the parked items ends: the
  // lookahead is full of them, so the pass stands still too.
  bool get _allParked =>
      !_discovered &&
      _active.isEmpty &&
      _parked.isNotEmpty &&
      _held.length >= run.stagedAhead &&
      _queue.every((item) => identical(_parked[item.key], item));

  // The server confirmed [bytes] of [item]. The item may be over already (a late report of a
  // cancelled request), and then nothing is kept.
  void _movedOn(_Item item, int bytes) {
    final known = _underWay.containsKey(item);
    if (_observer == null || _halted || !known) return;
    _underWay[item] = bytes;
    if ((_underWayTotal - _underWayReported).abs() >= run.progressStep) _emit();
  }

  int get _underWayTotal =>
      _underWay.values.fold(0, (sum, bytes) => sum + bytes);

  // How much of the items under way is sent, in items: an item's share is over its open parts,
  // so that it is not whole while one of them is.
  double get _underWayShare => _underWay.entries.fold(0, (sum, e) {
    final size = e.key.row.size ?? 0;
    if (size <= 0) return sum;
    final parts = _tally.openParts(e.key.key.localId).clamp(1, 4);
    return sum + (e.value / size).clamp(0, 1) / parts;
  });

  void _setParked(_Item item) {
    if (_observer != null) _parked[item.key] = item;
  }

  void _unpark(_Item item) {
    if (identical(_parked[item.key], item)) _parked.remove(item.key);
  }

  // Tells the observer how the run stands, when that differs from the last report. Nothing
  // it does or throws reaches the run, and nothing is told once the last report is out.
  void _emit({String? stopReason, bool last = false}) {
    final observer = _observer;
    if (observer == null) return;
    final found = _plannedItems.length;
    final sending = last ? null : _underWay.entries.firstOrNull;
    final busy = {for (final item in _underWay.keys) item.key.localId};
    final waiting = [
      for (final item in _queue)
        if (!last &&
            !busy.contains(item.key.localId) &&
            !identical(_parked[item.key], item))
          item,
    ]..sort((a, b) => b.order.compareTo(a.order));
    final progress = RunProgress(
      runId: _runId,
      phase: last
          ? RunPhase.ended
          : _discovered
          ? RunPhase.transferring
          : RunPhase.discovering,
      itemsFound: found,
      itemsTotal: _discovered ? found : null,
      itemsDone: _tally.ended(PartEnd.uploaded),
      itemsSkipped: _tally.ended(PartEnd.skipped),
      itemsFailed: _tally.ended(PartEnd.failed),
      itemsWaiting: {for (final key in _parked.keys) key.localId}.length,
      itemsActive: _active.length,
      itemsLeft: _listed || _producerDone ? _tally.left : null,
      itemsOver: _tally.over,
      activeShare: last ? 0 : _underWayShare,
      startedAt: _startedAt,
      current: sending == null
          ? null
          : (
              localId: sending.key.key.localId,
              sent: sending.value,
              bytes: sending.key.row.size,
            ),
      next: {for (final item in waiting) item.key.localId}.take(4).toList(),
      saved: List.of(_saved),
      alreadyBackedUp: _listed ? _tally.ended(PartEnd.already) : null,
      holding: last ? null : _holding ?? (_allParked ? 'server-busy' : null),
      bytesDone: _bytes,
      bytesActive: last ? 0 : _underWayTotal,
      bytesTotal: _discovered && _plannedUnknownSizes == 0
          ? _plannedBytes
          : null,
      stopReason: last ? stopReason : null,
    );
    if (progress == _last) return;
    _last = progress;
    _underWayReported = progress.bytesActive;
    if (last) _observer = null;
    try {
      final Object? result = Function.apply(observer, [progress]);
      if (result is Future<Object?>) {
        unawaited(result.then<void>((_) {}, onError: (Object _) {}));
      }
    } on Object {
      // A screen that is gone is not a reason to stop a backup.
    }
  }

  void _start(_Item item) {
    _queue.remove(item);
    _unpark(item);
    late final Future<void> turn;
    _underWay[item] = 0;
    turn = _upload(item).whenComplete(() {
      _active.remove(turn);
      _underWay.remove(item);
      _emit();
      _wake.wake();
    });
    _active.add(turn);
    _emit();
  }

  Future<void> _upload(_Item item) async {
    final given = _presenceFor(item);
    final hash = item.row.generation?.blake3;
    // Only a positive answer that the link then confirmed is still right for the next item
    // with the same content.
    var confirmed = false;
    try {
      final outcome = await run.pipeline.upload(
        item.key,
        attempt: item.waits,
        cancel: _halt.future,
        ifGeneration: item.row.generation,
        presence: given,
        onProgress: (bytes) => _movedOn(item, bytes),
      );
      switch (outcome) {
        case ItemBackedUp():
          _serverAnswered();
          _waited = Duration.zero;
          _waitedUntil = null;
          confirmed =
              hash != null && (given?.present.containsKey(hash) ?? false);
          _uploaded++;
          _endTurn(item, PartEnd.uploaded);
          _bytes += item.row.size ?? 0;
          if (_paused && _storage == null) {
            // The store took a file: the pause is over, unless a 507 of this run says it is
            // not (checked again when the write comes up, after any renewal queued before it).
            _paused = false;
            await _writePause(() async {
              if (_storage == null) {
                await run.ledger.clearStoragePause(run.deviceId);
              }
            });
          }
        case ItemWaiting(:final wait, :final askedByServer, :final unreachable):
          if (unreachable &&
              _waitsForServer &&
              hash != null &&
              await _serverSilent(hash)) {
            // Nothing is counted or written: it goes again when the server answers.
            _silentSince ??= run.clock();
            _queue.add(item);
          } else {
            await _park(item, wait, askedByServer: askedByServer);
          }
        case ItemStorageFull(:final scope, :final recheckAfter):
          _storage ??= StorageFullStop(scope, recheckAfter);
          final recheckAt = run.clock().add(recheckAfter);
          await _writePause(
            () => run.ledger.pauseForStorage(
              run.deviceId,
              scope,
              recheckAt: recheckAt,
            ),
          );
          _stopWith('storage-full');
        case ItemSkipped():
          _skipped++;
          _endTurn(item, PartEnd.skipped);
        case ItemSignInRequired():
          _stopWith('sign-in-required');
        case ItemAccessDenied():
          _stopWith('access-denied');
        case ItemPaused(:final reason):
          _stopWith(reason);
        case ItemFailed(:final row):
          _failed++;
          // Until its last attempt it is tried again by itself, and waits as on the screen.
          _endTurn(
            item,
            row.status == 'failed' ? PartEnd.failed : PartEnd.left,
          );
        case ItemRestage() || ItemStale() || ItemNotReady():
          // Not this run's work any more (replaced, released, not there).
          _unplan(item);
          _endTurn(item);
        case ItemHandedOver(:final full, :final stop):
          // With the system now. When it takes no more, nothing further is staged or started.
          _unplan(item);
          _endTurn(item);
          if (full) _systemFull = true;
          if (stop != null) _stopWith(stop);
        case ItemCancelled():
          break;
      }
    } on Object catch (error, stack) {
      _fail(error, stack);
    }
    // What the turn found out (a claim that lapsed, content that is stored now, a wait) can
    // make the answer wrong for the next turn of this content, so that one, and a sibling with
    // the same content, ask the server again.
    if (hash != null && !confirmed) _known.remove(hash);
    if (!_queue.contains(item)) _held.remove(item);
  }
}

/// The library, asked for each item's bytes only while the network rule still allows it.
final class _CheckedBeforeOpen implements LibraryListingSource {
  _CheckedBeforeOpen(this._source, this._mayRead);

  final LibrarySource _source;
  final Future<bool> Function(String resource) _mayRead;

  @override
  Future<LibraryAccess> access() => _source.access();

  @override
  Stream<LibraryAsset> assets() => _source.assets();

  @override
  Stream<LibraryListing> listing() => _source.listing();

  @override
  Future<LibraryAsset?> named(String localId) => _source.namedById(localId);

  @override
  Stream<List<int>> open(String localId, String resource) async* {
    if (!await _mayRead(resource)) {
      throw const LibraryOriginalUnavailable(OriginalWait.notAllowed);
    }
    yield* _source.open(localId, resource);
  }
}

/// The library without its videos, for a policy that leaves them out: a video is not
/// scanned, staged or uploaded, and a Live Photo is its still alone.
final class _WithoutVideos implements LibraryListingSource {
  _WithoutVideos(this._source);

  final LibrarySource _source;

  @override
  Future<LibraryAccess> access() => _source.access();

  @override
  Stream<List<int>> open(String localId, String resource) =>
      _source.open(localId, resource);

  @override
  Stream<LibraryAsset> assets() async* {
    await for (final asset in _source.assets()) {
      if (asset.kind == LibraryKind.video) continue;
      yield asset.withoutPairedVideo();
    }
  }

  @override
  Stream<LibraryListing> listing() async* {
    await for (final listed in _source.listing()) {
      if (listed.kind == LibraryKind.video) continue;
      yield listed.withoutPairedVideo();
    }
  }

  @override
  Future<LibraryAsset?> named(String localId) async =>
      (await _source.namedById(localId))?.withoutPairedVideo();
}
