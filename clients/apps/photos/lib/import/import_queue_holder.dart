import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart';

import 'import_composition.dart' show ImportSessionStamp;
import 'import_queue.dart';
import 'import_queue_file.dart';
import 'import_queue_screen.dart';
import 'import_queue_source.dart';
import 'import_sign_out_intent.dart';

/// What one signed-in session offers of the import queue (photos-share-import 4.4c): whether
/// the account has any import to show, and the [ImportQueueSource] to show it over.
///
/// **Only a real, visible queue is offered.** [start] first asks for the session's binding
/// ([stamp]); with none, nothing is opened. Then it looks for the account's queue file and
/// opens one that exists, read-only and never making one ([OpenImportQueue]). The entry is
/// [offered] only when the file is this account's queue and at least one confirmed batch of the
/// binding's household is listed; a missing, empty, foreign, unreadable or unexpected file, or a
/// queue with no such batch, is not offered and nothing stays open. Nothing is ever called
/// "empty" for a file that could not be read: it is simply not offered.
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
  StreamSubscription<List<String>>? _watch;
  bool _disposed = false;
  Future<void>? _starting;
  bool _again = false;

  /// Whether there is anything to show: true only once a queue holding a batch of this binding
  /// was read, or a queue file exists that could not be read.
  ValueListenable<bool> get offered => _offered;

  /// What the screen shows; null while [offered] is false.
  ValueListenable<ImportQueueSource?> get source => _source;

  /// Looks for the queue once. Safe to call again: it only runs once at a time and does
  /// nothing after [dispose].
  Future<void> start() => _starting ??= _loop();

  /// Looks again after something may have made the queue (the first confirmed share of an
  /// account creates the file): a lookup that is still running is followed by exactly one more,
  /// because the running one may have looked before the file existed, however many refreshes
  /// asked. That includes a lookup whose source is open but still reading: it has offered
  /// nothing yet, and an empty answer takes it away. An offer that is already made is left to
  /// its live source, which follows the queue and takes the offer away by itself when the queue
  /// closes. Never makes a queue, and does nothing after [dispose].
  Future<void> refresh() {
    if (_disposed || _offered.value) {
      return _starting ?? Future<void>.value();
    }
    final running = _starting;
    if (running == null) return start();
    _again = true;
    return running;
  }

  // The lookup is no longer "running" in the same step that decides no refresh is waiting, so a
  // refresh is either taken by this loop or starts the next one, never lost between the two.
  Future<void> _loop() async {
    try {
      do {
        _again = false;
        await _run();
      } while (_again && !_disposed);
    } finally {
      _starting = null;
    }
  }

  Future<void> _run() async {
    if (_disposed || _live != null) return;
    final bound = stamp();
    if (bound == null) return;
    // A sign-out whose cleanup is not finished: nothing of the account is shown.
    if (importSignOutPendingBeside(file)) return;
    final ImportQueue? queue;
    try {
      queue = await _open(file, scope);
    } on Object {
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
    } on Object {
      // Closing, or a read that failed: nothing is known to show, so nothing is offered.
      await _release();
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

  /// Takes the offer away and closes what was opened, leaving the holder ready to [start]
  /// again.
  Future<void> _release() async {
    final live = _live;
    final queue = _queue;
    _live = null;
    _queue = null;
    _offered.value = false;
    _source.value = null;
    final watch = _watch?.cancel();
    _watch = null;
    await watch;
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
