import 'dart:async';

import 'album_guard.dart' show AlbumListing;
import 'destination_rules.dart' show DestinationOffer;
import 'foreground_import.dart';
import 'import_album_decision.dart';
import 'import_composition.dart' show ImportSessionStamp;
import 'import_folder_decision.dart';
import 'import_item_words.dart';
import 'import_library_check.dart';
import 'import_mobile_data.dart';
import 'import_progress_row.dart';
import 'import_queue.dart';
import 'import_queue_screen.dart';

/// The batches of one live binding, read from its real [ImportQueue] and, for
/// what runs in this process, from its [ForegroundImport] (photos-share-import
/// task 4.4b).
///
/// **Viewing only reads.** The source selects from the queue and asks the engine
/// what it holds; it never adopts a share, sends, resumes, recovers, or deletes
/// staging, and listing or mounting it writes nothing. The only calls that act
/// are the row's own Cancel, Resume and cleanup retry, each through the engine's
/// existing path and only on the person's tap.
///
/// **What is listed.** The confirmed batches of this binding's server, account
/// and household, newest first, so the share just added is on top. The household must be named: a stamp with an
/// empty one is refused, never read as "every household". A batch an earlier
/// process left is listed too, read from its persisted items: `settled` is the
/// items `done` or `skipped`, `leftOut` follows [ForegroundImport.isLeftOut], and
/// a batch with work left is `paused` for `not_running` (nothing runs it in this
/// process). Such a row has no Resume: the engine has no per-batch path to take
/// it up, only the account-wide [ForegroundImport.resumePending], which is not a
/// viewer's call. It does keep Cancel, which works on the queue's rows alone.
///
/// **Only what is listed.** The batches of the last good read are the whole
/// world of the rows: an engine event, a reading, a Cancel, a Resume or a cleanup
/// retry for any other id (a hidden household's batch, a batch of another
/// handle, an id nobody listed) is ignored or refused, and refused before the
/// engine is called. The [engine], when there is one, must run on this same
/// queue object.
///
/// **No change is missed.** The list is read after the screen subscribed to
/// [changes] (the first listener starts the first read). Every engine event for a
/// batch not in the list asks for a new read; a read asked for while one is in
/// flight makes the in-flight one run once more, so a batch added between that
/// read's select and its answer is in the next one, and the reads publish in the
/// order they began.
///
/// **One binding, ended for good.** The source answers for [stamp] under the
/// queue epoch it was made in. Once the app's [current] stamp differs, the
/// queue is closing, fenced or on another epoch (a sign-out ended, and a
/// recovery on the same handle reused its batch ids), or the source is [close]d,
/// it has ended: a read in flight is dropped, `changes` says
/// [ImportAccountClosing] so the screen clears its rows, readings are empty and
/// every action is refused, whatever the id. Nothing of another binding is ever
/// published, and an ended source does not come back.
final class QueueImportSource implements ImportQueueSource {
  /// A source for [stamp], reading [queue]. [engine] is the binding's foreground
  /// import, when there is one: without it every row is read-only. [current]
  /// reads the app's session stamp now; the source has ended once it differs.
  QueueImportSource({
    required this.queue,
    required this.stamp,
    ForegroundImport? engine,
    this.current,
  }) : _engine = engine,
       _epoch = queue.epoch {
    if (queue.scope != stamp.scope) {
      throw ArgumentError('The queue is not the stamp\'s account.');
    }
    if (stamp.household.trim().isEmpty) {
      throw ArgumentError('A binding with no household lists nothing.');
    }
    if (engine != null && !identical(engine.queue, queue)) {
      throw ArgumentError('The engine does not run on this queue.');
    }
    rows = _Rows(this);
    _changes = StreamController<List<String>>.broadcast(
      onListen: () {
        if (_batches == null) _ask();
      },
    );
    _engineSub = engine?.progress.listen(_onEngine);
  }

  /// The queue of this binding's account.
  final ImportQueue queue;

  @override
  final ImportSessionStamp stamp;

  final ForegroundImport? _engine;
  final int _epoch;

  /// Reads the app's session stamp now, when the owner has one.
  final ImportSessionStamp Function()? current;
  late final StreamController<List<String>> _changes;
  final StreamController<ImportProgress> _progress =
      StreamController<ImportProgress>.broadcast();
  StreamSubscription<ImportProgress>? _engineSub;

  List<String>? _batches;
  Set<String> _listed = const {};
  Map<String, ImportProgress> _derived = const {};
  Future<List<String>>? _inflight;
  bool _dirty = false;
  bool _closed = false;
  bool _ended = false;

  @override
  late final ImportRowSource rows;

  @override
  List<String>? get batches => _batches;

  @override
  Stream<List<String>> get changes => _changes.stream;

  // Whether this source may still answer: not closed or ended, the app's stamp is
  // still this one, and the queue is this account's live generation, under the
  // epoch the source was made in. One look that finds otherwise ends it.
  bool get _bound {
    if (_closed || _ended) return false;
    if (queue.isClosing ||
        queue.epoch != _epoch ||
        (current?.call() ?? stamp) != stamp) {
      _end();
      return false;
    }
    return true;
  }

  // The binding is over: rows, readings and actions are gone with it, and the
  // screen is told once so it clears what it shows.
  void _end() {
    if (_ended) return;
    _ended = true;
    _batches = null;
    _listed = const {};
    _derived = const {};
    if (!_closed) _changes.addError(const ImportAccountClosing());
  }

  @override
  Future<List<String>> reload() {
    final running = _inflight;
    if (running != null) {
      _dirty = true;
      return running;
    }
    final run = _drain();
    _inflight = run;
    return run.whenComplete(() {
      if (identical(_inflight, run)) _inflight = null;
    });
  }

  // Reads until nothing asked again meanwhile.
  Future<List<String>> _drain() async {
    late List<String> out;
    do {
      _dirty = false;
      out = await _read();
    } while (_dirty && _bound);
    // The binding may have ended since the last read answered, whether or not
    // another ask was waiting: a list of an ended binding is never handed out.
    if (!_bound) throw const ImportAccountClosing();
    return out;
  }

  Future<List<String>> _read() async {
    if (!_bound || await queue.isFenced()) {
      _end();
      throw const ImportAccountClosing();
    }
    final listed = await queue.batches();
    final ids = <String>[];
    final derived = <String, ImportProgress>{};
    final mine =
        listed
            .where(
              (b) =>
                  b.server == stamp.scope.server &&
                  b.account == stamp.scope.account &&
                  b.householdId == stamp.household &&
                  b.confirmedAt != null,
            )
            .toList()
          ..sort((a, b) {
            final byTime = b.createdAt.compareTo(a.createdAt);
            return byTime != 0 ? byTime : a.id.compareTo(b.id);
          });
    for (final b in mine) {
      if (_engine?.current(b.id) != null) {
        ids.add(b.id);
        continue;
      }
      final items = await queue.items(b.id);
      if (items.isEmpty) continue;
      ids.add(b.id);
      derived[b.id] = _reading(b, items);
    }
    // The answer of a binding that has ended is not published.
    final fenced = await queue.isFenced();
    if (fenced || !_bound) {
      _end();
      throw const ImportAccountClosing();
    }
    // A batch the engine took while its rows were being read has the engine's
    // own reading from now on: the older reading from the file is dropped here,
    // with nothing awaited between this look and the publication below.
    derived.removeWhere((id, _) => _engine?.current(id) != null);
    final before = _derived;
    _derived = derived;
    _listed = ids.toSet();
    _batches = List.unmodifiable(ids);
    _changes.add(_batches!);
    for (final e in derived.entries) {
      final old = before[e.key];
      if (old == null || !_same(old, e.value)) _progress.add(e.value);
    }
    return _batches!;
  }

  static bool _same(ImportProgress a, ImportProgress b) =>
      a.phase == b.phase &&
      a.total == b.total &&
      a.settled == b.settled &&
      a.leftOut == b.leftOut &&
      a.pausedFor == b.pausedFor;

  // What an earlier process left, from the persisted rows alone.
  static ImportProgress _reading(ImportBatchRow b, List<ImportItemRow> items) {
    final settled = items
        .where((i) => ForegroundImport.settledStates.contains(i.state))
        .length;
    final leftOut = items.where(ForegroundImport.isLeftOut).length;
    final phase = b.state == 'cancelled'
        ? ImportPhase.cancelled
        : settled == items.length
        ? ImportPhase.done
        : ImportPhase.paused;
    return ImportProgress(
      batchId: b.id,
      phase: phase,
      total: items.length,
      settled: settled,
      leftOut: leftOut,
      pausedFor: phase == ImportPhase.paused ? 'not_running' : null,
      createdAt: ForegroundImport.batchTime(b),
    );
  }

  // A read asked for by an event: its failure is the list's, said on [changes].
  void _ask() {
    if (_closed || _ended) return;
    unawaited(
      reload().then<void>(
        (_) {},
        onError: (Object error, StackTrace stack) {
          if (!_closed && !_ended) _changes.addError(error, stack);
        },
      ),
    );
  }

  // An engine event is a row's only when its batch is listed; another batch's is
  // at most a reason to read the list again.
  void _onEngine(ImportProgress p) {
    if (!_bound) return;
    if (_listed.contains(p.batchId)) {
      _progress.add(p);
    } else {
      _ask();
    }
  }

  /// Ends the source: later reads fail, an answer in flight is dropped and the
  /// engine is no longer listened to. The queue and the engine stay the owner's.
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    _batches = null;
    _listed = const {};
    _derived = const {};
    await _engineSub?.cancel();
    await _changes.close();
    await _progress.close();
  }
}

final class _Rows
    implements
        ImportRowSource,
        ImportItemSource,
        ImportAlbumSource,
        ImportFolderSource,
        ImportLibrarySource,
        ImportMobileDataSource {
  _Rows(this._source);

  final QueueImportSource _source;

  ForegroundImport? get _engine => _source._engine;

  bool _listedNow(String batchId) =>
      _source._bound && _source._listed.contains(batchId);

  // The engine of this binding, when the id is one of its listed batches.
  ForegroundImport? _live(String batchId) =>
      _listedNow(batchId) ? _engine : null;

  @override
  Stream<ImportProgress> get progress => _source._progress.stream;

  @override
  ImportProgress? current(String batchId) => !_listedNow(batchId)
      ? null
      : _engine?.current(batchId) ?? _source._derived[batchId];

  @override
  bool cleanupOwed(String batchId) =>
      _live(batchId)?.cleanupOwed(batchId) ?? false;

  static bool _over(ImportProgress? p) =>
      p == null ||
      p.phase == ImportPhase.done ||
      p.phase == ImportPhase.cancelled;

  @override
  bool canCancel(String batchId) => _engine != null && !_over(current(batchId));

  // Only a batch the engine itself holds can be run again.
  @override
  bool canResume(String batchId) => _live(batchId)?.canResume(batchId) ?? false;

  // The binding is live and lists [batchId], and the file's fence is clear: one look, made
  // before an action or a read and again after a read. A fence or epoch that moved ends the
  // source. Refused with [ImportAccountClosing] when the binding is over and with
  // [ImportUnknownBatch] for an id it did not list.
  Future<void> _check(String batchId) async {
    if (!_source._bound) throw const ImportAccountClosing();
    if (!_source._listed.contains(batchId)) throw const ImportUnknownBatch();
    final fenced = await _source.queue.isFenced();
    if (fenced || !_source._bound) {
      _source._end();
      throw const ImportAccountClosing();
    }
    if (!_source._listed.contains(batchId)) throw const ImportUnknownBatch();
  }

  // The one door of every action: [_check], all before the engine is called.
  Future<ForegroundImport> _admit(String batchId) async {
    final engine = _engine;
    if (engine == null) throw StateError('No engine to act with.');
    await _check(batchId);
    return engine;
  }

  // Reading only: the lines of a listed batch of the live binding, from the queue's own rows. The
  // fence is looked at before and after the read, so a sign-out through another handle hands out
  // no file name.
  @override
  Future<List<ImportItemLine>> items(String batchId) async {
    await _check(batchId);
    final lines = await readImportItemLines(
      _source.queue,
      batchId,
      _engine?.itemBytes(batchId) ?? const {},
      ImportItemWords.whyNotRunning(current(batchId)),
      _engine?.current(batchId)?.phase == ImportPhase.paused,
      ImportItemWords.whyWaiting(current(batchId)),
      _engine?.libraryNotFound(batchId) ?? const {},
    );
    await _check(batchId);
    return lines;
  }

  @override
  Future<bool> retryItem(String batchId, String itemId) async =>
      (await _admit(batchId)).retryItem(batchId, itemId);

  @override
  Future<int> retryAll(String batchId) async =>
      (await _admit(batchId)).retryAll(batchId);

  @override
  Future<bool> discardItem(String batchId, String itemId) async =>
      (await _admit(batchId)).discardItem(batchId, itemId);

  // Mobile data for one share goes through the same door: a listed batch of the live binding and
  // the engine that holds it.
  @override
  bool canUseMobileData(String batchId) =>
      _live(batchId)?.canUseMobileData(batchId) ?? false;

  @override
  Future<void> useMobileData(String batchId) async {
    await (await _admit(batchId)).useMobileData(batchId);
  }

  // The library check goes through the same door: a listed batch of the live binding, and the
  // engine that holds it; with no engine there is no check.
  @override
  bool canCheckLibrary(String batchId) => _live(batchId)?.library != null;

  @override
  Future<LibraryCheck> checkLibrary(String batchId) async =>
      (await _admit(batchId)).checkLibrary(batchId);

  // The album decisions go through the same door: a listed batch of the live binding, the engine
  // that holds it, and nothing for any other id.
  @override
  Future<AlbumHold?> albumHold(String batchId) async =>
      (await _admit(batchId)).albumHold(batchId);

  @override
  Future<DestinationOffer?> ownAlbums() async {
    final engine = _engine;
    if (engine == null || !_source._bound) return null;
    return engine.ownAlbums();
  }

  @override
  Future<bool> addAnyway(String batchId, AlbumListing shown) async =>
      (await _admit(batchId)).addAnyway(batchId, shown);

  @override
  Future<bool> chooseAlbum(String batchId, AlbumListing album) async =>
      (await _admit(batchId)).chooseAlbum(batchId, album);

  @override
  Future<bool> skipAlbum(String batchId) async =>
      (await _admit(batchId)).skipAlbum(batchId);

  @override
  Future<FolderHold?> folderHold(String batchId) async =>
      (await _admit(batchId)).folderHold(batchId);

  @override
  Future<FolderAnswer> importAnyway(String batchId, String shown) async =>
      (await _admit(batchId)).importAnyway(batchId, shown);

  @override
  Future<FolderAnswer> chooseNewFolder(String batchId) async =>
      (await _admit(batchId)).chooseNewFolder(batchId);

  @override
  Future<void> cancel(String batchId) async {
    final engine = await _admit(batchId);
    await engine.cancel(batchId);
    // A batch the engine did not hold has no event of its own: read it again.
    _source._ask();
  }

  @override
  Future<void> resume(String batchId) async {
    final engine = await _admit(batchId);
    await engine.resume(batchId);
  }

  @override
  Future<void> retryCleanup(String batchId) async {
    final engine = await _admit(batchId);
    await engine.retryCleanup(batchId: batchId);
  }
}
