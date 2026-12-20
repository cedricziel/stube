import 'dart:async';

import 'foreground_import.dart';
import 'import_composition.dart' show ImportSessionStamp;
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
/// and household (a stamp with no household, a viewer that is bound to none,
/// lists every household of the account), oldest first. A batch an earlier process left is listed too,
/// read from its persisted items: `settled` is the items `done` or `skipped`,
/// `leftOut` follows [ForegroundImport.isLeftOut], and a batch with work left is
/// `paused` for `not_running` (nothing runs it in this process). Such a row has
/// no Resume: the engine has no per-batch path to take it up, only the
/// account-wide [ForegroundImport.resumePending], which is not a viewer's call.
/// It does keep Cancel, which works on the queue's rows alone.
///
/// **No change is missed.** The list is read after the screen subscribed to
/// [changes] (the first listener starts the first read). Every engine event for a
/// batch not in the list asks for a new read; a read
/// asked for while one is in flight makes the in-flight one run once more, so a
/// batch added between that read's select and its answer is in the next one.
///
/// **One binding.** The source answers for [stamp] only. Once the app's
/// [current] stamp differs, the queue is closing or fenced, or the source is
/// [close]d, a read in flight is dropped and later reads fail with
/// [ImportAccountClosing]; nothing of another binding is ever published.
final class QueueImportSource implements ImportQueueSource {
  /// A source for [stamp], reading [queue]. [engine] is the binding's foreground
  /// import, when there is one: without it every row is read-only. [current]
  /// reads the app's session stamp now; the source is stale once it differs.
  QueueImportSource({
    required this.queue,
    required this.stamp,
    ForegroundImport? engine,
    this.current,
  }) : _engine = engine {
    if (queue.scope != stamp.scope) {
      throw ArgumentError('The queue is not the stamp\'s account.');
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

  /// Reads the app's session stamp now, when the owner has one.
  final ImportSessionStamp Function()? current;
  late final StreamController<List<String>> _changes;
  final StreamController<ImportProgress> _progress =
      StreamController<ImportProgress>.broadcast();
  StreamSubscription<ImportProgress>? _engineSub;

  List<String>? _batches;
  Map<String, ImportProgress> _derived = const {};
  Future<List<String>>? _inflight;
  bool _dirty = false;
  bool _closed = false;

  @override
  late final ImportRowSource rows;

  @override
  List<String>? get batches => _batches;

  @override
  Stream<List<String>> get changes => _changes.stream;

  // Whether this source may still answer: not closed, the app's stamp is still
  // this one, and the queue is this account's live generation.
  bool get _bound =>
      !_closed && !queue.isClosing && (current?.call() ?? stamp) == stamp;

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
    return out;
  }

  Future<List<String>> _read() async {
    if (!_bound || await queue.isFenced()) throw const ImportAccountClosing();
    final listed = await queue.batches();
    final ids = <String>[];
    final derived = <String, ImportProgress>{};
    final mine =
        listed
            .where(
              (b) =>
                  b.server == stamp.scope.server &&
                  b.account == stamp.scope.account &&
                  (stamp.household.isEmpty ||
                      b.householdId == stamp.household) &&
                  b.confirmedAt != null,
            )
            .toList()
          ..sort((a, b) {
            final byTime = a.createdAt.compareTo(b.createdAt);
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
    if (fenced || !_bound) throw const ImportAccountClosing();
    final before = _derived;
    _derived = derived;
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
    );
  }

  // A read asked for by an event: its failure is the list's, said on [changes].
  void _ask() {
    if (_closed) return;
    unawaited(
      reload().then<void>(
        (_) {},
        onError: (Object error, StackTrace stack) {
          if (!_closed && _bound) _changes.addError(error, stack);
        },
      ),
    );
  }

  void _onEngine(ImportProgress p) {
    if (_closed) return;
    _progress.add(p);
    if (!(_batches?.contains(p.batchId) ?? false)) _ask();
  }

  /// Ends the source: later reads fail, an answer in flight is dropped and the
  /// engine is no longer listened to. The queue and the engine stay the owner's.
  Future<void> close() async {
    if (_closed) return;
    _closed = true;
    await _engineSub?.cancel();
    await _changes.close();
    await _progress.close();
  }
}

final class _Rows implements ImportRowSource {
  _Rows(this._source);

  final QueueImportSource _source;

  ForegroundImport? get _engine => _source._engine;

  @override
  Stream<ImportProgress> get progress => _source._progress.stream;

  @override
  ImportProgress? current(String batchId) =>
      _engine?.current(batchId) ?? _source._derived[batchId];

  @override
  bool cleanupOwed(String batchId) => _engine?.cleanupOwed(batchId) ?? false;

  static bool _over(ImportProgress? p) =>
      p == null ||
      p.phase == ImportPhase.done ||
      p.phase == ImportPhase.cancelled;

  @override
  bool canCancel(String batchId) => _engine != null && !_over(current(batchId));

  // Only a batch the engine itself holds can be run again.
  @override
  bool canResume(String batchId) =>
      _engine?.current(batchId)?.phase == ImportPhase.paused;

  @override
  Future<void> cancel(String batchId) async {
    final engine = _engine;
    if (engine == null) throw StateError('No engine to cancel with.');
    await engine.cancel(batchId);
    // A batch the engine did not hold has no event of its own: read it again.
    _source._ask();
  }

  @override
  Future<void> resume(String batchId) async {
    final engine = _engine;
    if (engine == null) throw StateError('No engine to resume with.');
    await engine.resume(batchId);
  }

  @override
  Future<void> retryCleanup(String batchId) async {
    final engine = _engine;
    if (engine == null) throw StateError('No engine to clean up with.');
    await engine.retryCleanup(batchId: batchId);
  }
}
