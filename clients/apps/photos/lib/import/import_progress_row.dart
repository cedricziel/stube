import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'foreground_import.dart';

/// What the progress row needs of the foreground import (photos-share-import
/// task 4.3h): the engine's own readings and its own cancel, resume and cleanup.
/// The row decides none of them.
abstract interface class ImportRowSource {
  /// The engine's [ForegroundImport.progress], [ForegroundImport.current],
  /// [ForegroundImport.cancel], [ForegroundImport.resume],
  /// [ForegroundImport.cleanupOwed] and [ForegroundImport.retryCleanup].
  factory ImportRowSource.of(ForegroundImport engine) = _EngineSource;

  /// Every change of a batch's progress.
  Stream<ImportProgress> get progress;

  /// A batch's progress now, or null.
  ImportProgress? current(String batchId);

  /// Whether the batch's staged copies are still owed a deletion.
  bool cleanupOwed(String batchId);

  /// Cancels the batch through the engine's existing path.
  Future<void> cancel(String batchId);

  /// Runs a paused batch again.
  Future<void> resume(String batchId);

  /// Tries the owed deletions again.
  Future<void> retryCleanup();
}

final class _EngineSource implements ImportRowSource {
  _EngineSource(this._engine);

  final ForegroundImport _engine;

  @override
  Stream<ImportProgress> get progress => _engine.progress;
  @override
  ImportProgress? current(String batchId) => _engine.current(batchId);
  @override
  bool cleanupOwed(String batchId) => _engine.cleanupOwed(batchId);
  @override
  Future<void> cancel(String batchId) => _engine.cancel(batchId);
  @override
  Future<void> resume(String batchId) => _engine.resume(batchId);
  @override
  Future<void> retryCleanup() => _engine.retryCleanup();
}

/// The fixed words of the row: never a file name, a path, a batch id or an error.
abstract final class ImportRowWords {
  /// Why a batch is paused, from the engine's own reason.
  static String pause(String? reason) => switch (reason) {
    'offline' ||
    'roaming' ||
    'waiting_for_wifi' ||
    'no_conditions' ||
    'conditions_unavailable' => 'Waiting for a connection that is allowed.',
    'account_mismatch' ||
    'household_mismatch' => 'Waiting for the account this was shared for.',
    'access' || 'auth_retry' => 'Sign in again to continue.',
    'unavailable' => 'The server could not be reached.',
    'unreadable' => 'A file could not be read.',
    'waiting_asset' ||
    'not_added_to_album' ||
    'adding_to_album' => 'The files are uploaded; the album step is waiting.',
    _ => 'Resume to try again.',
  };

  /// What was really added, left out and what is still open.
  static String counts(ImportProgress p) {
    final added = p.settled - p.leftOut;
    final parts = <String>[
      '$added of ${p.total} added',
      if (p.leftOut > 0) '${p.leftOut} left out',
    ];
    return parts.join(' · ');
  }
}

/// The progress of ONE batch of the foreground import, with its cancel.
///
/// It shows the engine's reading and every later one, for its own batch only.
/// Done is said only for the engine's own `done` (every file linked or left
/// out), with the counts; a stop says how far it got; staged copies that could
/// not be removed are said so, with a retry. Cancel and retry reach the engine
/// once per tap, however often the button is hit.
class ImportProgressRow extends StatefulWidget {
  /// A row for [batchId].
  const ImportProgressRow({
    required this.source,
    required this.batchId,
    super.key,
  });

  /// The engine, as the row sees it.
  final ImportRowSource source;

  /// The batch the row is for.
  final String batchId;

  @override
  State<ImportProgressRow> createState() => _ImportProgressRowState();
}

class _ImportProgressRowState extends State<ImportProgressRow> {
  StreamSubscription<ImportProgress>? _sub;
  ImportProgress? _reading;
  bool _cancelling = false;
  bool _busy = false;

  @override
  void initState() {
    super.initState();
    // Listen first, then read: a change between the two is never missed.
    _sub = widget.source.progress.listen((p) {
      if (p.batchId == widget.batchId && mounted) setState(() => _reading = p);
    });
    _reading = widget.source.current(widget.batchId);
  }

  @override
  void dispose() {
    unawaited(_sub?.cancel());
    super.dispose();
  }

  Future<void> _run(Future<void> Function() act) async {
    if (_busy) return;
    _busy = true;
    try {
      await act();
    } finally {
      _busy = false;
      if (mounted) setState(() {});
    }
  }

  void _cancel() {
    if (_cancelling) return;
    setState(() => _cancelling = true);
    unawaited(
      _run(() async {
        try {
          await widget.source.cancel(widget.batchId);
        } on Object {
          _cancelling = false;
          rethrow;
        }
      }),
    );
  }

  @override
  Widget build(BuildContext context) {
    final p = _reading;
    if (p == null) return const SizedBox.shrink();
    final tokens = Theme.of(context).extension<StubeTokens>();
    final owed = widget.source.cleanupOwed(widget.batchId);
    final over =
        p.phase == ImportPhase.done || p.phase == ImportPhase.cancelled;
    final (status, detail) = _words(p);
    return Padding(
      padding: EdgeInsets.symmetric(vertical: tokens?.space2 ?? 0),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Semantics(
            liveRegion: true,
            container: true,
            child: StubeProgressRow(
              label: status,
              done: p.settled,
              total: p.total,
              detail: detail,
            ),
          ),
          if (owed)
            Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
              child: const StubeMessageBlock.error(
                message: "Couldn't remove the copies. Try again.",
              ),
            ),
          Wrap(
            alignment: WrapAlignment.end,
            children: <Widget>[
              if (owed)
                TextButton(
                  key: const ValueKey('import-retry'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => unawaited(_run(widget.source.retryCleanup)),
                  child: const Text('Remove copies'),
                ),
              if (p.phase == ImportPhase.paused)
                TextButton(
                  key: const ValueKey('import-resume'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => unawaited(
                          _run(() => widget.source.resume(widget.batchId)),
                        ),
                  child: const Text('Resume'),
                ),
              if (!over)
                TextButton(
                  key: const ValueKey('import-cancel'),
                  style: touchTarget(),
                  onPressed: _cancelling ? null : _cancel,
                  child: const Text('Cancel'),
                ),
            ],
          ),
        ],
      ),
    );
  }

  (String, String?) _words(ImportProgress p) {
    if (_cancelling && p.phase != ImportPhase.cancelled) {
      return ('Cancelling', null);
    }
    return switch (p.phase) {
      ImportPhase.queued => ('Waiting for the earlier share', null),
      ImportPhase.preparing => ('Preparing', null),
      ImportPhase.planning => (
        'Checking what is already in your library',
        null,
      ),
      ImportPhase.sending => ('Uploading', ImportRowWords.counts(p)),
      ImportPhase.paused => (
        'Paused. ${ImportRowWords.pause(p.pausedFor)}',
        ImportRowWords.counts(p),
      ),
      ImportPhase.done => ('Done', ImportRowWords.counts(p)),
      ImportPhase.cancelled => (
        'Cancelled',
        p.settled > 0
            ? '${ImportRowWords.counts(p)} before you stopped'
            : 'Nothing had been added',
      ),
    };
  }
}
