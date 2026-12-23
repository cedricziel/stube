import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../when_words.dart';
import 'album_guard.dart' show AlbumListing;
import 'destination_rules.dart' show DestinationOffer;
import 'foreground_import.dart';
import 'import_album_decision.dart';
import 'import_item_list.dart';
import 'import_item_words.dart';
import 'import_reasons.dart';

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

  /// Whether the batch can be cancelled through a real engine path. A row
  /// offers Cancel only when this is true, so no button does nothing.
  bool canCancel(String batchId);

  /// Whether a paused batch can be run again by the engine. A row offers
  /// Resume only when this is true.
  bool canResume(String batchId);

  /// Cancels the batch through the engine's existing path.
  Future<void> cancel(String batchId);

  /// Runs a paused batch again.
  Future<void> resume(String batchId);

  /// Tries the batch's owed deletion again, and no other batch's.
  Future<void> retryCleanup(String batchId);
}

final class _EngineSource
    implements ImportRowSource, ImportItemSource, ImportAlbumSource {
  _EngineSource(this._engine);

  final ForegroundImport _engine;

  @override
  Stream<ImportProgress> get progress => _engine.progress;
  @override
  ImportProgress? current(String batchId) => _engine.current(batchId);
  @override
  bool cleanupOwed(String batchId) => _engine.cleanupOwed(batchId);
  @override
  bool canCancel(String batchId) => true;
  @override
  bool canResume(String batchId) => _engine.canResume(batchId);
  @override
  Future<void> cancel(String batchId) => _engine.cancel(batchId);
  @override
  Future<void> resume(String batchId) => _engine.resume(batchId);
  @override
  Future<void> retryCleanup(String batchId) =>
      _engine.retryCleanup(batchId: batchId);
  @override
  Future<List<ImportItemLine>> items(String batchId) => readImportItemLines(
    _engine.queue,
    batchId,
    _engine.itemBytes(batchId),
    ImportItemWords.whyNotRunning(_engine.current(batchId)),
    _engine.current(batchId)?.phase == ImportPhase.paused,
    ImportItemWords.whyWaiting(_engine.current(batchId)),
  );
  @override
  Future<bool> retryItem(String batchId, String itemId) =>
      _engine.retryItem(batchId, itemId);
  @override
  Future<int> retryAll(String batchId) => _engine.retryAll(batchId);
  @override
  Future<bool> discardItem(String batchId, String itemId) =>
      _engine.discardItem(batchId, itemId);
  @override
  Future<AlbumHold?> albumHold(String batchId) => _engine.albumHold(batchId);
  @override
  Future<DestinationOffer?> ownAlbums() => _engine.ownAlbums();
  @override
  Future<bool> addAnyway(String batchId, AlbumListing shown) =>
      _engine.addAnyway(batchId, shown);
  @override
  Future<bool> chooseAlbum(String batchId, AlbumListing album) =>
      _engine.chooseAlbum(batchId, album);
  @override
  Future<bool> skipAlbum(String batchId) => _engine.skipAlbum(batchId);

  // One engine is one source: a parent that rebuilds with a new wrapper of the
  // same engine does not reset a row that is in the middle of a cancel.
  @override
  bool operator ==(Object other) =>
      other is _EngineSource && identical(other._engine, _engine);

  @override
  int get hashCode => identityHashCode(_engine);
}

/// The fixed words of the row: never a file name, a path, a batch id or an error.
abstract final class ImportRowWords {
  /// Why a batch is paused, from the engine's own reason ([ImportReasons]); [byItself] is the
  /// engine's own word that it goes on without the person.
  static String pause(String? reason, {bool byItself = false}) =>
      ImportReasons.words(reason, byItself: byItself);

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
    this.now = DateTime.now,
    super.key,
  });

  /// The time now, for the time of the share; a test sets it.
  final DateTime Function() now;

  /// The engine, as the row sees it.
  final ImportRowSource source;

  /// The batch the row is for.
  final String batchId;

  @override
  State<ImportProgressRow> createState() => _ImportProgressRowState();
}

const _albumChanged =
    'The album changed. Choose another album or skip the album.';
const _notWaiting = 'This share is not waiting for a decision any more.';

class _ImportProgressRowState extends State<ImportProgressRow> {
  StreamSubscription<ImportProgress>? _sub;
  ImportProgress? _reading;
  bool _cancelling = false;
  bool _cancelFailed = false;
  bool _busy = false;
  bool _showFiles = false;

  /// What may be decided at the album step, for a paused share whose source can decide it.
  AlbumHold? _hold;

  /// Counts the reads of [_hold]: an older answer never overwrites a newer one.
  int _holdReads = 0;

  /// What the last album decision could not do, said in words.
  String? _albumNote;

  /// Counts the batches this state has shown: an answer to a call made for an
  /// earlier one is dropped, so nothing of it (an error, a busy flag) is kept.
  int _shown = 0;

  @override
  void initState() {
    super.initState();
    _attach();
  }

  @override
  void didUpdateWidget(ImportProgressRow old) {
    super.didUpdateWidget(old);
    if (old.batchId != widget.batchId || old.source != widget.source) {
      _attach();
    }
  }

  void _attach() {
    _shown++;
    _busy = _cancelling = _cancelFailed = _showFiles = false;
    _hold = null;
    _albumNote = null;
    _holdReads++;
    unawaited(_sub?.cancel());
    final batch = widget.batchId;
    // Listen first, then read: a change between the two is never missed.
    _sub = widget.source.progress.listen((p) {
      if (p.batchId != batch || !mounted) return;
      setState(() {
        // The state moved on: an old failure to cancel is not shown beside it.
        if (!_same(_reading, p)) {
          _cancelFailed = false;
          _albumNote = null;
        }
        _reading = p;
      });
      _readHold();
    });
    _reading = widget.source.current(batch);
    _readHold();
  }

  static bool _same(ImportProgress? a, ImportProgress b) =>
      a != null &&
      a.phase == b.phase &&
      a.settled == b.settled &&
      a.leftOut == b.leftOut &&
      a.bytesDone == b.bytesDone &&
      a.bytesTotal == b.bytesTotal &&
      a.pausedFor == b.pausedFor &&
      a.goesOnByItself == b.goesOnByItself;

  @override
  void dispose() {
    unawaited(_sub?.cancel());
    super.dispose();
  }

  /// Runs one call of the source, one at a time; false if it threw. The error
  /// goes to the framework's reporter, never to the screen.
  Future<bool> _run(Future<void> Function() act) async {
    final shown = _shown;
    _busy = true;
    var ok = true;
    try {
      await act();
    } on Object catch (error, stack) {
      ok = false;
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: error,
          stack: stack,
          library: 'photos import progress row',
        ),
      );
    }
    if (shown == _shown && mounted) setState(() => _busy = false);
    return ok;
  }

  void _act(Future<void> Function() act) {
    if (!_busy) unawaited(_run(act).then((_) => _readHold()));
  }

  // The album decisions of a paused share, read again whenever the share moved or the person
  // acted; a share that is not paused, or a source that cannot decide, has none.
  void _readHold() {
    final ImportAlbumSource? source = switch (widget.source) {
      final ImportAlbumSource decides => decides,
      _ => null,
    };
    if (source == null) return;
    final read = ++_holdReads;
    if (_reading?.phase != ImportPhase.paused) {
      if (_hold != null && mounted) setState(() => _hold = null);
      return;
    }
    unawaited(() async {
      AlbumHold? hold;
      try {
        hold = await source.albumHold(widget.batchId);
      } on Object {
        hold = null;
      }
      if (!mounted || read != _holdReads) return;
      setState(() => _hold = hold);
    }());
  }

  // One album decision: [decide] asks the person, then the engine, and answers false when the
  // engine refused (the share or the album is not what the person was shown). A failure says
  // "Couldn't do that. Try again."; a refusal says [refused], since trying again cannot help.
  Future<void> _decideAlbum(
    Future<bool> Function(ImportAlbumSource source, AlbumHold hold) decide,
    String refused,
  ) async {
    final ImportAlbumSource? source = switch (widget.source) {
      final ImportAlbumSource decides => decides,
      _ => null,
    };
    final hold = _hold;
    if (source == null || hold == null || _busy) return;
    final shown = _shown;
    setState(() => _albumNote = null);
    var applied = true;
    final ok = await _run(() async => applied = await decide(source, hold));
    if (!mounted || shown != _shown) return;
    setState(
      () => _albumNote = !ok
          ? "Couldn't do that. Try again."
          : applied
          ? null
          : refused,
    );
    _readHold();
  }

  void _cancel() {
    if (_cancelling || _busy) return;
    final shown = _shown;
    setState(() {
      _cancelling = true;
      _cancelFailed = false;
    });
    unawaited(
      _run(() => widget.source.cancel(widget.batchId)).then((ok) {
        if (ok || shown != _shown || !mounted) return;
        setState(() {
          _cancelling = false;
          _cancelFailed = true;
        });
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
    final ImportItemSource? items = switch (widget.source) {
      final ImportItemSource readable => readable,
      _ => null,
    };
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
              done: p.bytesTotal > 0 ? p.bytesDone : p.settled,
              total: p.bytesTotal > 0 ? p.bytesTotal : p.total,
              detail: detail,
            ),
          ),
          if (p.createdAt != null)
            Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
              child: Text(
                'Shared ${whenWords(context, p.createdAt!, widget.now())}',
                key: const ValueKey('import-time'),
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          if (_cancelFailed && !over)
            Semantics(
              liveRegion: true,
              container: true,
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
                child: const StubeMessageBlock.error(
                  message: "Couldn't cancel. Try again.",
                ),
              ),
            ),
          if (owed)
            Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
              child: const StubeMessageBlock.error(
                message: "Couldn't remove temporary copies.",
              ),
            ),
          if (_albumNote != null && _hold != null)
            Semantics(
              liveRegion: true,
              container: true,
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
                child: StubeMessageBlock.error(message: _albumNote!),
              ),
            ),
          Wrap(
            alignment: WrapAlignment.end,
            children: <Widget>[
              if (items != null && p.total > 0)
                TextButton(
                  key: const ValueKey('import-files'),
                  style: touchTarget(),
                  onPressed: () => setState(() => _showFiles = !_showFiles),
                  child: Text(_showFiles ? 'Hide files' : 'Show files'),
                ),
              if (owed)
                TextButton(
                  key: const ValueKey('import-retry'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _act(
                          () => widget.source.retryCleanup(widget.batchId),
                        ),
                  child: const Text('Remove temporary copies'),
                ),
              if (_hold case final hold?) ...[
                if (hold.audience)
                  TextButton(
                    key: const ValueKey('import-album-add-anyway'),
                    style: touchTarget(),
                    onPressed: _busy
                        ? null
                        : () => _decideAlbum((source, hold) async {
                            final shown = await askAddAnyway(
                              context,
                              source,
                              hold,
                            );
                            return shown == null ||
                                await source.addAnyway(widget.batchId, shown);
                          }, _albumChanged),
                    child: const Text('Add anyway'),
                  ),
                TextButton(
                  key: const ValueKey('import-album-choose'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _decideAlbum((source, hold) async {
                          final album = await askAnotherAlbum(
                            context,
                            source,
                            hold,
                          );
                          return album == null ||
                              await source.chooseAlbum(widget.batchId, album);
                        }, _notWaiting),
                  child: const Text('Choose another album'),
                ),
                TextButton(
                  key: const ValueKey('import-album-skip'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _decideAlbum((source, hold) async {
                          return !await askSkipAlbum(context) ||
                              await source.skipAlbum(widget.batchId);
                        }, _notWaiting),
                  child: const Text('Skip the album'),
                ),
              ],
              if (p.phase == ImportPhase.paused &&
                  widget.source.canResume(widget.batchId))
                TextButton(
                  key: const ValueKey('import-resume'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _act(() => widget.source.resume(widget.batchId)),
                  child: const Text('Resume'),
                ),
              if (!over && widget.source.canCancel(widget.batchId))
                TextButton(
                  key: const ValueKey('import-cancel'),
                  style: touchTarget(),
                  onPressed: _cancelling ? null : _cancel,
                  child: Text(_cancelFailed ? 'Cancel again' : 'Cancel'),
                ),
            ],
          ),
          if (items != null && _showFiles)
            ImportItemList(
              items: items,
              changes: widget.source.progress,
              batchId: widget.batchId,
            ),
        ],
      ),
    );
  }

  (String, String?) _words(ImportProgress p) {
    if (_cancelling &&
        !(p.phase == ImportPhase.done || p.phase == ImportPhase.cancelled)) {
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
        'Paused. ${ImportRowWords.pause(p.pausedFor, byItself: p.goesOnByItself)}',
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
