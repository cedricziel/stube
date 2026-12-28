import 'dart:async';
import 'dart:io';

import 'package:drift/drift.dart' show QueryExecutor;
import 'package:flutter/foundation.dart'
    show ValueListenable, ValueNotifier, visibleForTesting;
import 'package:http/http.dart' as http;
import 'package:stube_core/stube_core.dart' show AccountSession;

import '../backup/backup_policy.dart' show DeviceConditions;
import 'album_guard.dart' show AlbumList;
import 'albums_adapter.dart' show SdkAlbums;
import 'import_composition.dart';
import 'import_gate.dart';
import 'import_owner.dart';
import 'import_queue.dart';
import 'import_queue_file.dart';
import 'import_sign_out_intent.dart';
import 'inbox_takeover.dart';
import 'send_conditions_cache.dart';
import 'share_eligibility.dart';
import 'share_intake.dart' show ShareIntakeBridge;
import 'staging_adoption.dart';
import 'staging_area.dart';

/// Opens the account's writable import queue at [file] for [scope]; the
/// production one creates the file, a test may count or watch it.
typedef OpenImportWriter = Future<ImportQueue> Function(
  QueryExecutor executor,
  AccountScope scope, {
  SendConditionsReader? conditions,
});

/// What [ImportSession.tryOpen] came to.
sealed class ImportOpening {
  const ImportOpening();
}

/// The import is open: its [composition] is published.
final class ImportOpened extends ImportOpening {
  /// The opened import.
  const ImportOpened(this.composition);

  /// The composition of the session.
  final ImportComposition composition;
}

/// Another engine or process of the app owns the account's import right now (a session, a
/// sign-out pass or a gate read of it). Nothing was touched and nothing was made, and the same call
/// can succeed once that owner lets go: a caller that can wait asks again, and is the one that
/// says when it stops.
final class ImportHeldElsewhere extends ImportOpening {
  /// The answer.
  const ImportHeldElsewhere();
}

/// Nothing opens, and asking again does not change that by itself: the session ended or moved off
/// its binding, the sign-out ledger does not let the account import (or a cleanup is owed), the
/// owner cannot be opened, or the queue cannot be used (not this account's, newer, fenced).
final class ImportClosed extends ImportOpening {
  /// The answer.
  const ImportClosed();
}

/// The writable import of ONE signed-in session object, built the first time a
/// share is taken and ended with the session (photos-share-import 4.3f/4.4).
///
/// Nothing here exists until [open] is called, and [open] is called only once
/// a share has passed the app's eligibility. The viewer of the Imports entry
/// never goes through it: that reads the file the writer made, read-only.
///
/// What it owns, all under the account's own durable folder:
///
/// - `<durable>/import/queue.sqlite`, the account's queue (the file the viewer
///   reads), opened with a [SendConditionsCache] so a claim sees the phone's
///   network and the session's binding;
/// - `<durable>/import/staging`, the account's staging area, free space asked
///   from the platform for the volume that holds it;
/// - the [ImportComposition] over both, whose adapters are bound to [session].
///
/// It is bound to the [ImportSessionStamp] it was opened under: [stamp] returns
/// null (the session is not the active one, the token has no household or was
/// revoked) or another stamp and nothing it built sends or stages any more
/// (the composition checks it at every request). [end] completes [ended] once,
/// stops the conditions, closes the queue, and is final: a new session object
/// or another binding gets a new [ImportSession].
final class ImportSession {
  /// The import of [session] under [durable], read through [stamp].
  ImportSession({
    required this.session,
    required this.durable,
    required this.scope,
    required this._stamp,
    required this._bridge,
    required this._httpClient,
    required this._conditions,
    required this._freeSpace,
    required this._onAuthenticationFailure,
    required this._ledger,
    this._photosModuleOn,
    this._inbox,
    OpenImportWriter? openWriter,
    this._clock,
    this._bounds = const StagingBounds(),
    this.stopWait = const Duration(seconds: 5),
    this.conditionsEvery = const Duration(seconds: 5),
    this._watchEvery = const Duration(seconds: 1),
    this._newBatchId,
  }) : _openWriter = openWriter ?? _openFile;

  /// How long [end] waits for the runs that are going on to stop before it closes the queue.
  final Duration stopWait;

  /// How often the running import reads the phone's conditions again.
  final Duration conditionsEvery;

  /// The session every adapter of this import is bound to.
  final AccountSession session;

  /// The account's durable folder.
  final Directory durable;

  /// The account's scope, as the queue and staging spell it.
  final AccountScope scope;

  final ImportSessionStamp? Function() _stamp;
  final ShareIntakeBridge _bridge;
  final http.Client _httpClient;
  final Future<DeviceConditions> Function() _conditions;
  final Future<int> Function(Directory directory) _freeSpace;
  final Future<void> Function(AccountSession session) _onAuthenticationFailure;
  final ImportGateLedger _ledger;
  final bool Function(AccountSession session)? _photosModuleOn;
  final ShareInboxOf? _inbox;
  final OpenImportWriter _openWriter;
  final Duration Function()? _clock;
  final StagingBounds _bounds;
  final Duration _watchEvery;
  final String Function()? _newBatchId;

  final _ended = Completer<void>();
  Future<ImportOpening>? _opening;
  ImportComposition? _composition;
  final _published = ValueNotifier<ImportComposition?>(null);
  ImportQueue? _queue;
  StagingArea? _area;
  Future<void>? _inboxResume;
  SendConditionsCache? _cache;
  ImportSessionStamp? _opened;
  ImportOwnership? _owned;

  static Future<ImportQueue> _openFile(
    QueryExecutor executor,
    AccountScope scope, {
    SendConditionsReader? conditions,
  }) => ImportQueue.open(executor, scope, conditions: conditions);

  /// Completes once, when [end] was called.
  Future<void> get ended => _ended.future;

  /// Whether [end] was called.
  bool get isEnded => _ended.isCompleted;

  /// Whether the last open failed on a read or write of the queue, which may pass.
  bool get failedToOpen => _failedToOpen;
  bool _failedToOpen = false;

  /// The composition, once [open] made it; null before and after.
  ImportComposition? get composition => _composition;

  /// Tells, once [open] published its composition (made and resumed), that it did, and tells
  /// again when the session takes it back: what a screen opened before the publication waits on.
  /// Its value is [composition].
  ValueListenable<ImportComposition?> get published => _published;

  /// The queue the composition runs on, once [open] made it.
  ImportQueue? get queue => _queue;

  /// The stamp the import was opened under; null until [open] made it.
  ImportSessionStamp? get openedUnder => _opened;

  /// The stamp the session carries now, or one no request can match once it
  /// carries none or the import ended: what a source that must answer with a
  /// stamp compares against.
  ImportSessionStamp get currentStamp => stampNow ?? _noBinding;

  /// The phone's network and the session's binding as a claim would read them
  /// now; null until [open] made the conditions.
  SendConditions? get conditionsNow => _cache?.call();

  /// Reads the phone's network again (a phone does not tell a background app about it), so the
  /// next claim sees it as it is now: asked when the app returns to the front.
  Future<void> refreshConditions() async => _cache?.refresh();

  /// The stamp the session carries now, or null when it carries none.
  ImportSessionStamp? get stampNow => isEnded ? null : _stamp();

  /// What the app knows for the eligibility gate, read again at every call:
  /// this session's account and household while it holds a binding, the
  /// account as signed out once ended, as unbound while it carries no
  /// household. The Photos module is on only when the injected answer says so:
  /// no answer is off.
  Future<EligibilityRead> read() async {
    final stamp = stampNow;
    if (isEnded) {
      return EligibilityView(generation: 0, signedOut: {scope});
    }
    if (stamp == null || stamp.scope != scope) {
      return EligibilityView(generation: 0, unbound: {scope});
    }
    return EligibilityView(
      generation: stamp.tokenGeneration,
      accounts: [
        EligibleAccount(scope: stamp.scope, household: stamp.household),
      ],
      photosModuleOn: _photosModuleOn?.call(session) ?? false,
    );
  }

  /// The composition of this session, made on the first call and reused for as
  /// long as the session carries the binding it was made under; null when the
  /// session holds no binding now, carries another one than the composition
  /// was made under, was ended, or the queue cannot be opened (a file that is
  /// not this account's, a newer schema). A failure that is not one of those
  /// (a transient one) rejects.
  ///
  /// Concurrent calls share one attempt (single-flight). An attempt that
  /// failed, or ended in null, is forgotten as soon as it is over, so a later
  /// call tries again; only a made composition is kept, and it is handed out
  /// only while the live binding is still the one it was made under.
  Future<ImportComposition?> open() => tryOpen().then(
    (opening) => opening is ImportOpened ? opening.composition : null,
  );

  /// [open] with the reason it did not: [ImportOpened], [ImportHeldElsewhere] (another owner has
  /// the account: ask again later) or [ImportClosed] (it does not open, and waiting will not
  /// change that). The same single flight, and the same errors for a transient failure.
  Future<ImportOpening> tryOpen() {
    if (isEnded) return Future.value(const ImportClosed());
    final made = _composition;
    if (made != null) {
      return Future.value(
        _opened == _stamp() ? ImportOpened(made) : const ImportClosed(),
      );
    }
    final running = _opening;
    if (running != null) return running;
    final attempt = _make();
    _opening = attempt;
    unawaited(
      attempt.then<void>((_) {}, onError: (Object _) {}).whenComplete(() {
        if (identical(_opening, attempt)) _opening = null;
      }),
    );
    return attempt;
  }

  // Whether what [started] was made for is over: the session ended, or the
  // binding is no longer the one the attempt began under.
  bool _over(ImportSessionStamp started) => isEnded || _stamp() != started;

  // The account's import is written by one owner at a time across isolates and processes
  // ([ImportOwner]). An account that has an import is owned while the gate is read (nothing is
  // made for one the gate refuses); the writer's own ownership is taken before anything of the
  // import is made, kept for as long as the import is published, and given up on every other way
  // out. Another owner is not an error: nothing is touched, the answer is [ImportHeldElsewhere],
  // and a caller that can wait asks again (the share flow does, for a bounded time).
  Future<ImportOpening> _make() async {
    final started = _stamp();
    if (started == null || started.scope != scope) return const ImportClosed();
    await _earlierEnded();
    if (_over(started)) return const ImportClosed();
    final (:owned, :refusal) = await _ownedOnceGateIsClean(started);
    if (owned == null) return refusal ?? const ImportClosed();
    try {
      final made = await _makeOwned(started, owned);
      if (made == null) {
        owned.release();
        return const ImportClosed();
      }
      return ImportOpened(made);
    } on Object {
      owned.release();
      rethrow;
    }
  }

  // Settles the gate (an explicit sign-out's cleanup, then its acknowledgement) under the
  // account's ownership when it has one, and only then takes the writer's ownership: while the
  // gate is not clean nothing is made, staged or sent, and a kept or unknown history deletes
  // nothing. A gate settled with no owner is settled again once the writer owns the account: a
  // sign-out of another engine may have begun and ended in between. Null when the gate is not
  // clean, the binding moved or the owner cannot be opened (no ownership, closed), or another owner
  // has the account (no ownership, held elsewhere).
  Future<({ImportOwnership? owned, ImportOpening? refusal})>
  _ownedOnceGateIsClean(ImportSessionStamp started) async {
    const closed = (owned: null, refusal: ImportClosed());
    const elsewhere = (owned: null, refusal: ImportHeldElsewhere());
    final ImportOwnership? looking;
    try {
      looking = ImportOwner.tryAcquire(durable, onlyIfImportExists: true);
    } on Object {
      return closed;
    }
    if (looking == null) return elsewhere;
    // The writer's ownership goes to the caller only when everything below holds; on every other
    // way out, a throw included, it is given up here.
    ImportOwnership? writer;
    var handedOver = false;
    try {
      var refusal = await _gateRefusal();
      if (refusal != null) return (owned: null, refusal: refusal);
      if (_over(started)) return closed;
      writer = ImportOwner.tryAcquire(durable);
      if (writer == null) return elsewhere;
      if (looking.isNone) {
        refusal = await _gateRefusal();
        if (refusal != null) return (owned: null, refusal: refusal);
        if (_over(started)) return closed;
      }
      handedOver = true;
      return (owned: writer, refusal: null);
    } on Object {
      return closed;
    } finally {
      looking.release();
      if (!handedOver) writer?.release();
    }
  }

  Future<ImportComposition?> _makeOwned(
    ImportSessionStamp started,
    ImportOwnership owned,
  ) async {
    final folder = Directory('${durable.path}/$importQueueFolderName');
    final cache = SendConditionsCache(
      read: _conditions,
      stamp: () => isEnded ? null : _stamp(),
      clock: _clock,
      refreshEvery: conditionsEvery,
    );
    ImportQueue? queue;
    _failedToOpen = false;
    try {
      await folder.create(recursive: true);
      await cache.refresh();
      // Nothing is opened for a session that ended, or moved, while the phone was read.
      if (_over(started)) {
        cache.stop();
        return null;
      }
      queue = await _openWriter(
        openImportWriterDatabase(importQueueFileFor(durable)),
        scope,
        conditions: cache.call,
      );
      // A writer that opened late is closed, and nothing of it is published. A sign-out that
      // began while it opened blocks the account again: nothing is opened over it.
      if (_over(started) || importSignOutPending(durable)) {
        cache.stop();
        await queue.close();
        return null;
      }
      // A fenced queue (a sign-out that left only its fence, e.g. when its marker could not be
      // stored) takes no writer and no resume: the complete cleanup lifts the fence first.
      if (await queue.isFenced()) {
        cache.stop();
        await queue.close();
        return null;
      }
      final area = StagingArea(
        root: Directory('${folder.path}/$importStagingFolderName'),
        scope: scope,
        epoch: queue.epoch,
        bounds: _bounds,
        freeSpace: () => _freeSpace(folder),
      );
      final composition = ImportComposition(
        session: session,
        queue: queue,
        area: area,
        durable: durable,
        read: read,
        bridge: _bridge,
        httpClient: _httpClient,
        uploadClient: _httpClient,
        // The composition reads this once at construction (the binding must be
        // there) and then at every request: another binding, or none, stops it.
        stamp: () => (isEnded ? null : _stamp()) ?? _noBinding,
        sessionEnded: _ended.future,
        onAuthenticationFailure: _onAuthenticationFailure,
        newBatchId: _newBatchId,
        watchEvery: _watchEvery,
        refreshConditions: cache.refresh,
      );
      cache.start();
      // Nothing is published until the resume is over: a resume that fails, or that the session
      // outlives, must not leave a composition behind for the next open to hand out.
      try {
        await _sweepStaging(area, queue);
        await _resumeConfirmed(composition, area, started);
      } on Object {
        await _stopRuns(composition);
        rethrow;
      }
      if (_over(started) || importSignOutPending(durable)) {
        cache.stop();
        await _stopRuns(composition);
        await queue.close();
        return null;
      }
      _cache = cache;
      _area = area;
      _queue = queue;
      _owned = owned;
      _opened = started;
      _composition = composition;
      _published.value = composition;
      return composition;
    } on ImportQueueException catch (e) {
      _failedToOpen = e is ImportReadFailed;
      cache.stop();
      await queue?.close();
      return null;
    } on FileSystemException {
      _failedToOpen = true;
      cache.stop();
      await queue?.close();
      return null;
    } on Object {
      cache.stop();
      await queue?.close();
      rethrow;
    }
  }

  // Deletes what an earlier run left in this account's staging: a share that was being copied or
  // waiting for the person when the app was killed, or the activity was recreated and the share
  // staged again. Their files count against the cap, and nothing else ever removes them before
  // the TTL; enough of them and every share is refused as "earlier items are still waiting". The
  // open holds the account's owner, so no other engine copies for it: what is not this isolate's
  // own copy or sheet, and has no row, is dead whatever its lease says. A confirmed batch is
  // never touched here (the resume takes it up). Best effort: a failure leaves it for the next
  // start.
  Future<void> _sweepStaging(StagingArea area, ImportQueue queue) =>
      sweepStagingAtStart(
        area,
        () async => [for (final b in await queue.batches()) b.id],
      );

  // Takes up what an earlier run of the app left confirmed, once, when the import is made: the
  // only place that does, so every condition of [open] holds first (the binding, a finished
  // sign-out cleanup, this account's queue). Eligibility is read again here: the Photos module
  // is on and the account holds its household. Whatever the engine would not run (another
  // household, an unconfirmed share, mobile data nobody allowed) stays as it is. A failure
  // leaves the work for the next start; nothing repeats by itself.
  Future<void> _resumeConfirmed(
    ImportComposition composition,
    StagingArea area,
    ImportSessionStamp started,
  ) async {
    if (_over(started) || importSignOutPending(durable)) return;
    final read = await this.read();
    if (read is! EligibilityView ||
        !read.photosModuleOn ||
        read.accounts.isEmpty) {
      return;
    }
    if (_over(started) || importSignOutPending(durable)) return;
    await _takeOverInbox(area);
    if (_over(started) || importSignOutPending(durable)) return;
    try {
      await composition.engine.resumePending();
    } on Object {
      // Stays for the next start.
    }
  }

  /// Takes up what the iPhone Share extension confirmed since the import was made (the app was
  /// in the background, or the person came back from the share sheet), and runs it. One at a time;
  /// nothing on a platform without an inbox, before the import is published, or after it ended.
  Future<void> resumeInbox() {
    final running = _inboxResume;
    if (running != null) return running;
    final composition = _composition;
    final area = _area;
    final started = _opened;
    if (_inbox == null ||
        composition == null ||
        area == null ||
        started == null) {
      return Future<void>.value();
    }
    final attempt = _resumeConfirmed(composition, area, started);
    _inboxResume = attempt;
    return attempt.whenComplete(() {
      if (identical(_inboxResume, attempt)) _inboxResume = null;
    });
  }

  // Moves what the iPhone Share extension confirmed for this account out of the App Group inbox
  // into this account's staging, so the resume that follows adopts it like any other confirmed
  // batch (task 5.4). Nothing on any other platform: there is no inbox. A batch of a sign-in an
  // explicit sign-out ended is deleted, never taken; one that an authentication failure left is
  // taken once the same account signs in again. Best effort: what fails stays in the inbox for the
  // next start, and nothing here may stop the resume of what the app already has.
  Future<void> _takeOverInbox(StagingArea area) async {
    final find = _inbox;
    if (find == null) return;
    final ShareInbox? inbox;
    try {
      inbox = await find();
    } on Object {
      return;
    }
    if (inbox == null) return;
    // The sweep only tidies: whatever it cannot do must not keep a confirmed share from the take-over.
    try {
      await inbox.sweep(ttl: _bounds.ttl);
    } on Object {
      // Stays for the next start.
    }
    try {
      final read = await _ledger.read(session.record.accountKey, hasData: true);
      await area.takeOver(inbox, endedSignIns: read.endedSignIns);
    } on Object {
      // Stays for the next start.
    }
  }

  // Why the ledger does not let the account's import open, after settling what it can settle (see
  // [settleImportGate]); null when it does. A marker the ledger does not explain also keeps the gate
  // shut. An import that appeared under another owner while the gate was read is that owner's.
  Future<ImportOpening?> _gateRefusal() async {
    final gate = await settleImportGate(
      durable: durable,
      scope: scope,
      accountKey: session.record.accountKey,
      ledger: _ledger,
      inbox: _inbox,
    );
    if (gate == ImportGate.ownedElsewhere) return const ImportHeldElsewhere();
    if (gate == ImportGate.clean && !importSignOutPending(durable)) return null;
    return const ImportClosed();
  }

  /// The caller's own albums as the confirmation sheet lists them, over this
  /// session's guarded transport: it asks nothing once the session moved from
  /// the binding the import was opened under.
  AlbumList albums() => SdkAlbums.forSession(
    session,
    httpClient: _httpClient,
    isCurrent: () => !isEnded && _opened != null && _stamp() == _opened,
    onAuthenticationFailure: _onAuthenticationFailure,
    cancel: _ended.future,
  );

  Future<void>? _ending;

  /// Ends the import for good. It is ended AT ONCE (the first call completes [ended] before it
  /// returns, so [isEnded] is true and any open in flight sees it at its next look), the
  /// conditions stop, and the returned future finishes the teardown:
  ///
  /// * a published import: the runs stop at their next look and the queue closes once they have
  ///   (a bounded wait of [stopWait]);
  /// * an open that is still running (the conditions are being read or the writer is opening):
  ///   the wait is for that open to come back and close the late queue it made, also bounded by
  ///   [stopWait], whether it ends in a queue or an error. After the bound the open still closes
  ///   its late queue on its own and publishes nothing.
  ///
  /// Every call returns the same future: the teardown runs once, and no caller returns before it
  /// is done.
  Future<void> end() => _ending ??= _registered(_teardown());

  // The teardowns that are going on, by account folder, in this isolate only: an import made for
  // the same folder waits for every earlier one's runs to stop and its queue to close, so one
  // account never has two engines at once. Each leaves the set when it is over, so a quick one
  // never hides a slow one. Another process or isolate is kept out by the account's owner
  // ([ImportOwner]), which this import gives up only after its queue is closed.
  static final Map<String, Set<Future<void>>> _tearingDown = {};

  /// How many teardowns are going on in this isolate, for a test.
  @visibleForTesting
  static int get teardownsGoingOn =>
      _tearingDown.values.fold(0, (sum, going) => sum + going.length);

  Future<void> _registered(Future<void> teardown) {
    final key = durable.path;
    late final Future<void> done;
    done = teardown.whenComplete(() {
      final going = _tearingDown[key];
      if (going == null) return;
      going.remove(done);
      if (going.isEmpty) _tearingDown.remove(key);
    });
    (_tearingDown[key] ??= {}).add(done);
    return done;
  }

  // Waits for every other import of this account's folder that is being torn down, including
  // one that began while this waited.
  Future<void> _earlierEnded() async {
    while (true) {
      final earlier = [
        for (final going
            in _tearingDown[durable.path] ?? const <Future<void>>{})
          if (!identical(going, _ending)) going,
      ];
      if (earlier.isEmpty) return;
      for (final going in earlier) {
        try {
          await going;
        } on Object {
          // A teardown that failed is over.
        }
      }
    }
  }

  Future<void> _teardown() async {
    _ended.complete();
    _cache?.stop();
    final composition = _composition;
    final queue = _queue;
    final opening = _opening;
    _composition = null;
    _area = null;
    _published.value = null;
    composition?.engine.stopWatching();
    if (composition != null && queue != null) {
      // Every request of a run stops at its next look (the composition's checks all say no now)
      // and the ones in flight are cut by [ended]; the wait for them is bounded.
      await _stopRuns(composition);
      try {
        await queue.close();
      } on Object {
        // Already closed.
      }
      _owned?.release();
      _owned = null;
      return;
    }
    if (opening != null) await _boundedWait(opening);
  }

  // Lets the runs of a composition stop at their next look (its checks all say no once the
  // session is over or moved), waiting at most [stopWait]. A run that is still in flight after
  // that may yet write or delete under the account's import, so the account stays owned until the
  // engine is idle: the teardown does not give the account to another engine under a live run.
  Future<void> _stopRuns(ImportComposition composition) async {
    final idle = composition.engine.whenIdle();
    if (await _boundedWait(idle)) return;
    final hold = ImportOwner.tryAcquire(durable);
    if (hold == null) return;
    unawaited(
      idle
          .then<void>((_) {}, onError: (Object _) {})
          .whenComplete(hold.release),
    );
  }

  // Waits for [work] for at most [stopWait]; whatever it ends in (a value, an error) has
  // finished, and the timer never outlives the wait. True when it finished, false when the wait
  // gave up.
  Future<bool> _boundedWait(Future<void> work) async {
    final gaveUp = Completer<bool>();
    final timer = Timer(stopWait, () => gaveUp.complete(false));
    try {
      return await Future.any<bool>([
        work.then((_) => true, onError: (Object _) => true),
        gaveUp.future,
      ]);
    } finally {
      timer.cancel();
    }
  }

  // What the composition reads once the session holds no binding: it can match
  // no request, so every request is refused.
  static const _noBinding = ImportSessionStamp(
    scope: AccountScope(server: '', account: ''),
    household: '',
    tokenGeneration: -1,
    aclEpoch: -1,
  );
}

/// The sweep of the start of an import (see `ImportSession._sweepStaging`): with the ids of the
/// batches the queue has rows for. When the rows cannot be read nothing is deleted: a batch of the
/// engine would be taken for a dead copy.
@visibleForTesting
Future<void> sweepStagingAtStart(
  StagingArea area,
  Future<Iterable<String>> Function() rowIds,
) async {
  try {
    await area.sweep(batchIdsWithRows: {...await rowIds()}, ownsAccount: true);
  } on Object {
    // Stays for the next start.
  }
}
