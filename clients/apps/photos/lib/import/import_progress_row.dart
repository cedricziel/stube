import 'dart:async';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import '../texts/import_words.dart';
import '../texts/photos_texts.dart';
import '../when_words.dart';
import 'album_guard.dart' show AlbumListing;
import 'destination_rules.dart' show DestinationOffer;
import 'foreground_import.dart';
import 'import_album_decision.dart';
import 'import_folder_decision.dart';
import 'import_item_list.dart';
import 'import_item_words.dart';
import 'import_library_check.dart';
import 'import_mobile_data.dart';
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
    implements
        ImportRowSource,
        ImportItemSource,
        ImportAlbumSource,
        ImportFolderSource,
        ImportLibrarySource,
        ImportMobileDataSource {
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
    sent: _engine.itemBytes(batchId),
    share: _engine.current(batchId),
    canAct: _engine.current(batchId)?.phase == ImportPhase.paused,
    notInLibrary: _engine.libraryNotFound(batchId),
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
  @override
  Future<FolderHold?> folderHold(String batchId) => _engine.folderHold(batchId);
  @override
  Future<FolderAnswer> importAnyway(String batchId, String shown) =>
      _engine.importAnyway(batchId, shown);
  @override
  Future<FolderAnswer> chooseNewFolder(String batchId) =>
      _engine.chooseNewFolder(batchId);
  @override
  bool canUseMobileData(String batchId) => _engine.canUseMobileData(batchId);
  @override
  Future<void> useMobileData(String batchId) async {
    await _engine.useMobileData(batchId);
  }

  @override
  bool canCheckLibrary(String batchId) => _engine.library != null;
  @override
  Future<LibraryCheck> checkLibrary(String batchId) =>
      _engine.checkLibrary(batchId);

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
  static String pause(
    String? reason, {
    bool byItself = false,
    ImportWords says = const EnglishImportWords(),
  }) => ImportReasons.words(reason, byItself: byItself, says: says);

  /// What was really added, left out and what is still open.
  static String counts(ImportProgress p, ImportWords says) =>
      says.counts(p.settled - p.leftOut, p.total, p.leftOut);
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

class _ImportProgressRowState extends State<ImportProgressRow> {
  StreamSubscription<ImportProgress>? _sub;
  ImportProgress? _reading;
  bool _cancelling = false;
  bool _cancelFailed = false;
  bool _busy = false;

  /// Whether a call to the server is out for a decision (not while the person is asked).
  bool _working = false;
  bool _showFiles = false;

  /// What may be decided at the album step, for a paused share whose source can decide it.
  AlbumHold? _hold;

  /// What may be decided for a paused share held because its landing folder is shared.
  FolderHold? _folder;

  /// Counts the reads of [_hold]: an older answer never overwrites a newer one.
  int _holdReads = 0;

  /// What the last album or folder decision could not do, said in words.
  String? _note;

  /// What the last library check said, and whether it is a problem rather than an answer.
  String? _libraryNote;
  bool _libraryProblem = false;

  /// Counts the checks: the list of files is read again after each.
  int _checks = 0;

  /// Counts the batches this state has shown: an answer to a call made for an
  /// earlier one is dropped, so nothing of it (an error, a busy flag) is kept.
  int _shown = 0;

  /// The words of the screen around the row, also after a wait.
  late ImportWords _says;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _says = ImportWords.of(context);
  }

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
    _busy = _working = _cancelling = _cancelFailed = _showFiles = false;
    _hold = _folder = null;
    _note = _libraryNote = null;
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
          _note = _libraryNote = null;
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
    if (mounted) {
      setState(() => _busy = true);
    } else {
      _busy = true;
    }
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
    if (shown == _shown && mounted) {
      setState(() => _busy = _working = false);
    }
    return ok;
  }

  void _setWorking(bool on) {
    if (mounted) setState(() => _working = on);
  }

  // A call to the server for a decision, with the row saying it is working.
  Future<T> _workWhile<T>(Future<T> Function() call) async {
    _setWorking(true);
    try {
      return await call();
    } finally {
      _setWorking(false);
    }
  }

  void _act(Future<void> Function() act) {
    if (!_busy) unawaited(_run(act).then((_) => _readHold()));
  }

  // The album and folder decisions of a paused share, read again whenever the share moved or the
  // person acted; a share that is not paused, or a source that cannot decide, has none.
  void _readHold() {
    final ImportAlbumSource? albums = switch (widget.source) {
      final ImportAlbumSource decides => decides,
      _ => null,
    };
    final ImportFolderSource? folders = switch (widget.source) {
      final ImportFolderSource decides => decides,
      _ => null,
    };
    if (albums == null && folders == null) return;
    final read = ++_holdReads;
    if (_reading?.phase != ImportPhase.paused) {
      if ((_hold != null || _folder != null) && mounted) {
        setState(() => _hold = _folder = null);
      }
      return;
    }
    unawaited(() async {
      AlbumHold? hold;
      FolderHold? folder;
      try {
        hold = await albums?.albumHold(widget.batchId);
      } on Object {
        hold = null;
      }
      try {
        folder = await folders?.folderHold(widget.batchId);
      } on Object {
        folder = null;
      }
      if (!mounted || read != _holdReads) return;
      setState(() {
        _hold = hold;
        _folder = folder;
      });
    }());
  }

  // One album or folder decision: [decide] asks the person, then the engine, and answers false when
  // the engine refused (the share, the album or the folder is not what the person was shown). A
  // failure says "Couldn't do that. Try again."; a refusal says [refused], since for an album that
  // changed trying again cannot help.
  Future<void> _decide(Future<bool> Function() decide, String refused) async {
    if (_busy) return;
    final shown = _shown;
    setState(() => _note = null);
    var applied = true;
    final ok = await _run(() async => applied = await decide());
    if (!mounted || shown != _shown) return;
    setState(
      () => _note = !ok
          ? _says.tryThatAgain
          : applied
          ? null
          : refused,
    );
    _readHold();
  }

  Future<void> _decideAlbum(
    Future<bool> Function(ImportAlbumSource source, AlbumHold hold) decide,
    String refused,
  ) {
    final ImportAlbumSource? source = switch (widget.source) {
      final ImportAlbumSource decides => decides,
      _ => null,
    };
    final hold = _hold;
    if (source == null || hold == null) return Future<void>.value();
    return _decide(() => decide(source, hold), refused);
  }

  // A folder decision: [decide] asks the person and then the engine, and answers null when the
  // person said no, else what came of it. What it says stays after the hold is gone: a folder
  // that could not be checked has no buttons, and its words must not go with them.
  Future<void> _decideFolder(
    Future<FolderAnswer?> Function(ImportFolderSource source, FolderHold hold)
    decide,
  ) async {
    final ImportFolderSource? source = switch (widget.source) {
      final ImportFolderSource decides => decides,
      _ => null,
    };
    final hold = _folder;
    if (source == null || hold == null || _busy) return;
    final shown = _shown;
    setState(() => _note = null);
    FolderAnswer? answer;
    final ok = await _run(() async => answer = await decide(source, hold));
    if (!mounted || shown != _shown) return;
    setState(
      () => _note = !ok
          ? _says.tryThatAgain
          : switch (answer) {
              null || FolderAnswer.done => null,
              FolderAnswer.changed => _says.folderChanged,
              FolderAnswer.couldNotCheck => _says.folderUnreadable,
              FolderAnswer.parentShared => _says.noPrivateFolder,
              FolderAnswer.notNow => _says.notWaiting,
            },
    );
    _readHold();
  }

  // The library check of a finished share: asks the engine, then says what came of it.
  Future<void> _checkLibrary(ImportLibrarySource source) async {
    if (_busy) return;
    final shown = _shown;
    setState(() => _libraryNote = null);
    LibraryCheck? result;
    final ok = await _run(
      () async =>
          result = await _workWhile(() => source.checkLibrary(widget.batchId)),
    );
    if (!mounted || shown != _shown) return;
    setState(() {
      _checks++;
      _libraryNote = ok && result != null
          ? _says.library(result!)
          : _says.library(
              const LibraryCheck(LibraryCheckOutcome.couldNotCheck),
            );
      _libraryProblem =
          !ok ||
          result == null ||
          (result!.outcome != LibraryCheckOutcome.checked &&
              result!.outcome != LibraryCheckOutcome.nothing);
    });
  }

  // Asks once, then discards every file of the share that is held.
  Future<bool> _discardHeld(ImportItemSource items) async {
    final batch = widget.batchId;
    final held = [
      for (final line in await items.items(batch))
        if (line.held && line.canDiscard) line,
    ];
    if (held.isEmpty) return false;
    if (!mounted) return true;
    final sure = await showStubeDialog<bool>(
      context: context,
      builder: (dialog) => AlertDialog(
        title: Text(_says.discardAllTitle),
        content: Text(
          _says.discardAllNote(maybeAdded: held.any((l) => l.mayBeInFiles)),
        ),
        actions: <Widget>[
          TextButton(
            style: touchTarget(),
            onPressed: () => Navigator.of(dialog).pop(false),
            child: Text(_says.cancel),
          ),
          TextButton(
            style: touchTarget(),
            onPressed: () => Navigator.of(dialog).pop(true),
            child: Text(_says.discard),
          ),
        ],
      ),
    );
    if (sure != true || !mounted || batch != widget.batchId) return true;
    var all = true;
    await _workWhile(() async {
      for (final line in held) {
        all = await items.discardItem(batch, line.id) && all;
      }
    });
    return all;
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
    final ImportLibrarySource? library = switch (widget.source) {
      final ImportLibrarySource checks
          when p.phase == ImportPhase.done &&
              checks.canCheckLibrary(widget.batchId) =>
        checks,
      _ => null,
    };
    final ImportMobileDataSource? mobileData = switch (widget.source) {
      final ImportMobileDataSource data
          when p.phase == ImportPhase.paused &&
              p.pausedFor == 'waiting_for_wifi' &&
              data.canUseMobileData(widget.batchId) =>
        data,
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
                _says.shared(
                  whenWords(
                    context,
                    p.createdAt!,
                    widget.now(),
                    PhotosTexts.ofScreen(context),
                  ),
                ),
                key: const ValueKey('import-time'),
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          // A share that waits for the person does not go on by being opened.
          if (!over && (p.phase != ImportPhase.paused || p.goesOnByItself))
            Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
              child: Text(
                // Android goes on by itself, a wait too (7.1, 7.4).
                defaultTargetPlatform == TargetPlatform.android
                    ? _says.goesOn
                    : _says.goesOnLater,
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ),
          if (_cancelFailed && !over)
            Semantics(
              liveRegion: true,
              container: true,
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
                child: StubeMessageBlock.error(message: _says.cancelFailed),
              ),
            ),
          if (owed)
            Padding(
              padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
              child: StubeMessageBlock.error(message: _says.copiesLeft),
            ),
          // A decision asks the server before it answers: say so, or a tap looks ignored.
          if (_working && !_cancelling) StubeLoading(label: _says.working),
          if (_note != null)
            Semantics(
              liveRegion: true,
              container: true,
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
                child: StubeMessageBlock.error(message: _note!),
              ),
            ),
          if (_libraryNote != null)
            Semantics(
              liveRegion: true,
              child: Padding(
                key: const ValueKey('import-library-note'),
                padding: EdgeInsets.symmetric(horizontal: tokens?.space4 ?? 0),
                child: _libraryProblem
                    ? StubeMessageBlock.error(message: _libraryNote!)
                    : StubeMessageBlock.info(message: _libraryNote!),
              ),
            ),
          Wrap(
            alignment: WrapAlignment.end,
            children: <Widget>[
              if (library != null)
                TextButton(
                  key: const ValueKey('import-library-check'),
                  style: touchTarget(),
                  onPressed: _busy ? null : () => _checkLibrary(library),
                  child: Text(_says.checkLibrary),
                ),
              if (items != null && p.total > 0)
                TextButton(
                  key: const ValueKey('import-files'),
                  style: touchTarget(),
                  onPressed: () => setState(() => _showFiles = !_showFiles),
                  child: Text(_showFiles ? _says.hideFiles : _says.showFiles),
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
                  child: Text(_says.removeCopies),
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
                              working: _setWorking,
                            );
                            return shown == null ||
                                await _workWhile(
                                  () => source.addAnyway(widget.batchId, shown),
                                );
                          }, _says.albumChanged),
                    child: Text(_says.addAnyway),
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
                              await _workWhile(
                                () => source.chooseAlbum(widget.batchId, album),
                              );
                        }, _says.notWaiting),
                  child: Text(_says.anotherAlbum),
                ),
                TextButton(
                  key: const ValueKey('import-album-skip'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _decideAlbum((source, hold) async {
                          return !await askSkipAlbum(context) ||
                              await _workWhile(
                                () => source.skipAlbum(widget.batchId),
                              );
                        }, _says.notWaiting),
                  child: Text(_says.skipAlbum),
                ),
              ],
              if (_folder case final folder?) ...[
                if (folder.importAnyway)
                  TextButton(
                    key: const ValueKey('import-folder-import-anyway'),
                    style: touchTarget(),
                    onPressed: _busy
                        ? null
                        : () => _decideFolder((source, hold) async {
                            if (!await askImportAnyway(context, hold.name)) {
                              return null;
                            }
                            return _workWhile(
                              () => source.importAnyway(
                                widget.batchId,
                                hold.seen ?? '',
                              ),
                            );
                          }),
                    child: Text(_says.importAnyway),
                  ),
                TextButton(
                  key: const ValueKey('import-folder-new'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _decideFolder((source, hold) async {
                          if (!await askNewFolder(context, hold.name)) {
                            return null;
                          }
                          return _workWhile(
                            () => source.chooseNewFolder(widget.batchId),
                          );
                        }),
                  child: Text(_says.newFolder),
                ),
              ],
              if (mobileData != null)
                TextButton(
                  key: const ValueKey('import-mobile-data'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _act(
                          () => mobileData.useMobileData(widget.batchId),
                        ),
                  child: Text(_says.mobileData(_left(p))),
                ),
              // Held after its week: decided here, without opening the file list.
              if (items != null &&
                  p.phase == ImportPhase.paused &&
                  p.pausedFor == 'unfinished') ...[
                TextButton(
                  key: const ValueKey('import-row-retry'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _decide(
                          () async => await items.retryAll(widget.batchId) > 0,
                          _says.notWaiting,
                        ),
                  child: Text(_says.retry),
                ),
                TextButton(
                  key: const ValueKey('import-row-discard'),
                  style: touchTarget(),
                  onPressed: _busy
                      ? null
                      : () => _decide(
                          () => _discardHeld(items),
                          _says.notWaiting,
                        ),
                  child: Text(_says.discard),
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
                  child: Text(_says.resume),
                ),
              if (!over && widget.source.canCancel(widget.batchId))
                TextButton(
                  key: const ValueKey('import-cancel'),
                  style: touchTarget(),
                  onPressed: _cancelling || _busy ? null : _cancel,
                  child: Text(_cancelFailed ? _says.cancelAgain : _says.cancel),
                ),
            ],
          ),
          if (items != null && _showFiles)
            ImportItemList(
              key: ValueKey(_checks),
              items: items,
              changes: widget.source.progress,
              batchId: widget.batchId,
            ),
        ],
      ),
    );
  }

  // The bytes that are still to go up, or null when they are not known.
  static int? _left(ImportProgress p) {
    final left = p.bytesTotal - p.bytesDone;
    return p.bytesTotal <= 0 || left <= 0 ? null : left;
  }

  (String, String?) _words(ImportProgress p) {
    if (_cancelling &&
        !(p.phase == ImportPhase.done || p.phase == ImportPhase.cancelled)) {
      return (_says.cancelling, null);
    }
    final counts = ImportRowWords.counts(p, _says);
    return switch (p.phase) {
      ImportPhase.queued => (_says.queued, null),
      ImportPhase.preparing => (_says.preparing, null),
      ImportPhase.planning => (_says.planning, null),
      ImportPhase.sending => (_says.uploading, counts),
      ImportPhase.paused => (
        _says.paused(
          ImportRowWords.pause(
            p.pausedFor,
            byItself: p.goesOnByItself,
            says: _says,
          ),
        ),
        counts,
      ),
      ImportPhase.done => (_says.done, counts),
      ImportPhase.cancelled => (
        _says.cancelled,
        p.settled > 0 ? _says.stoppedAfter(counts) : _says.stoppedBefore,
      ),
    };
  }
}
