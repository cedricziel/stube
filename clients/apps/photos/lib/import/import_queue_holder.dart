import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'foreground_import.dart' show ImportProgress;
import 'import_composition.dart' show ImportSessionStamp;
import 'import_progress_row.dart';
import 'import_queue.dart';
import 'import_queue_file.dart';
import 'import_queue_screen.dart';
import 'import_queue_source.dart';

/// What one signed-in session offers of the import queue (photos-share-import 4.4c): whether
/// the account has any import to show, and the [ImportQueueSource] to show it over.
///
/// **Only a real queue is offered.** [start] first asks for the session's binding ([stamp]);
/// with none, nothing is opened. Then it looks for the account's queue file and opens one that
/// exists, never making one ([OpenImportQueue]); no file, or a queue with no batch of this
/// binding, is [offered] false and nothing stays open. A file that exists but cannot be read is
/// offered, over a source that says it cannot read and retries the open: an unreadable file is
/// never called empty.
///
/// **Viewing only.** There is no engine: every row is read-only, the source reads and writes
/// nothing of the queue, and no share, staging or network is touched. Acting on a batch needs
/// the import's composition, which nothing in the app builds yet.
///
/// **One session.** The holder belongs to one session. [dispose] (sign-out, another account,
/// a server switch, the app going away) ends the source, closes the queue, cancels every
/// listener and clears [offered] and [source]; nothing is kept for the next account. An
/// answer that arrives after the dispose is dropped and what it opened is closed. A source
/// that ends on its own (the binding moved: token generation, ACL epoch, a sign-out begun by
/// any handle of the file) takes the offer away the same way.
final class ImportQueueHolder {
  /// A holder of the queue at [file] for [scope]. [stamp] reads the session's binding now (null
  /// while it has none: nothing is opened then and the offer is off); [open] opens the file.
  ImportQueueHolder({
    required this.file,
    required this.scope,
    required this.stamp,
    OpenImportQueue? open,
  }) : _open = open ?? openExistingImportQueue;

  /// The queue file of the account.
  final File file;

  /// The server and account of the queue.
  final AccountScope scope;

  /// The session's binding now, or null while it has none.
  final ImportSessionStamp? Function() stamp;

  final OpenImportQueue _open;

  final ValueNotifier<bool> _offered = ValueNotifier<bool>(false);
  final ValueNotifier<ImportQueueSource?> _source =
      ValueNotifier<ImportQueueSource?>(null);

  ImportQueue? _queue;
  QueueImportSource? _live;
  _UnreadableSource? _stuck;
  StreamSubscription<List<String>>? _watch;
  bool _disposed = false;
  Future<void>? _starting;

  /// Whether there is anything to show: true only once a queue holding a batch of this binding
  /// was read, or a queue file exists that could not be read.
  ValueListenable<bool> get offered => _offered;

  /// What the screen shows; null while [offered] is false.
  ValueListenable<ImportQueueSource?> get source => _source;

  /// Looks for the queue once. Safe to call again: it only runs once at a time and does
  /// nothing after [dispose].
  Future<void> start() => _starting ??= _run().whenComplete(() {
    _starting = null;
  });

  Future<void> _run() async {
    if (_disposed || _live != null) return;
    final bound = stamp();
    if (bound == null) return;
    final ImportQueue? queue;
    try {
      queue = await _open(file, scope);
    } on Object {
      if (_disposed) return;
      _unreadable(bound);
      return;
    }
    if (queue == null) return;
    if (_disposed) {
      await _closeQuietly(queue);
      return;
    }
    final QueueImportSource live;
    try {
      live = QueueImportSource(
        queue: queue,
        stamp: bound,
        current: () => stamp() ?? _noBinding(bound),
      );
    } on Object {
      await _closeQuietly(queue);
      if (!_disposed) _unreadable(bound);
      return;
    }
    _queue = queue;
    _live = live;
    _watch = live.changes.listen(
      (_) {},
      onError: (Object error) {
        if (error is ImportAccountClosing) unawaited(_release());
      },
    );
    List<String> listed;
    try {
      listed = await live.reload();
    } on ImportAccountClosing {
      await _release();
      return;
    } on Object {
      if (_disposed || _live != live) return;
      // The queue opened but would not be read: offer it, and the screen says so.
      _offered.value = true;
      _source.value = live;
      return;
    }
    if (_disposed || _live != live) return;
    if (listed.isEmpty) {
      await _release();
      return;
    }
    _source.value = live;
    _offered.value = true;
  }

  // A binding that never equals the session's: the source has ended once the session has none.
  static ImportSessionStamp _noBinding(ImportSessionStamp of) =>
      ImportSessionStamp(
        scope: of.scope,
        household: of.household,
        tokenGeneration: -1,
        aclEpoch: -1,
      );

  void _unreadable(ImportSessionStamp bound) {
    late final _UnreadableSource retrying;
    retrying = _UnreadableSource(bound, () {
      if (_disposed || !identical(_stuck, retrying)) return;
      unawaited(_release().then((_) => start()));
    });
    _stuck = retrying;
    _source.value = retrying;
    _offered.value = true;
  }

  /// Takes the offer away and closes what was opened, leaving the holder ready to [start]
  /// again.
  Future<void> _release() async {
    final live = _live;
    final queue = _queue;
    final stuck = _stuck;
    _stuck = null;
    _live = null;
    _queue = null;
    _offered.value = false;
    _source.value = null;
    final watch = _watch?.cancel();
    _watch = null;
    await watch;
    await stuck?.close();
    await live?.close();
    if (queue != null) await _closeQuietly(queue);
  }

  /// Ends the holder: the source is closed, the queue closed, the offer cleared. Final.
  Future<void> dispose() async {
    if (_disposed) return;
    _disposed = true;
    await _release();
    _offered.dispose();
    _source.dispose();
  }

  static Future<void> _closeQuietly(ImportQueue queue) async {
    try {
      await queue.close();
    } on Object {
      // Nothing more is to be done with a queue that will not close.
    }
  }
}

// The source of a queue file that exists but could not be opened: it says it cannot read, and
// asking again looks at the file again (through the holder, which then offers a new source).
final class _UnreadableSource implements ImportQueueSource {
  _UnreadableSource(this.stamp, this._again);

  @override
  final ImportSessionStamp stamp;

  final void Function() _again;

  late final StreamController<List<String>> _changes =
      StreamController<List<String>>.broadcast(
        onListen: () => scheduleMicrotask(() {
          if (!_changes.isClosed) _changes.addError(const ImportReadFailed());
        }),
      );

  Future<void> close() => _changes.close();

  @override
  List<String>? get batches => null;

  @override
  Stream<List<String>> get changes => _changes.stream;

  @override
  Future<List<String>> reload() async {
    _again();
    throw const ImportReadFailed();
  }

  @override
  ImportRowSource get rows => const _NoRows();
}

final class _NoRows implements ImportRowSource {
  const _NoRows();

  @override
  Stream<ImportProgress> get progress => const Stream.empty();
  @override
  ImportProgress? current(String batchId) => null;
  @override
  bool cleanupOwed(String batchId) => false;
  @override
  bool canCancel(String batchId) => false;
  @override
  bool canResume(String batchId) => false;
  @override
  Future<void> cancel(String batchId) async {}
  @override
  Future<void> resume(String batchId) async {}
  @override
  Future<void> retryCleanup(String batchId) async {}
}
