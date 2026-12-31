import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';
import 'archive_name.dart';
import 'photos_selection_action.dart';
import 'texts/archive_words.dart';
import 'texts/library_words.dart';

/// A panel that checks the active export again before publishing the file.
abstract interface class PhotosArchivePanel implements SaveDialog {
  @override
  /// The panel shows [message] to the person.
  Future<bool> save({
    required String sourcePath,
    bool Function()? isCurrent,
    String? message,
  });
}

/// The iOS document picker opens Files. A desktop panel chooses a file directly.
PhotosSelectionKind archiveKind(SaveDialog dialog) =>
    dialog is PhotosArchivePanel
    ? PhotosSelectionKind.saveZip
    : PhotosSelectionKind.saveZipToFiles;

/// What the page says, worded when it is shown.
typedef _Said = String Function(ArchiveWords says);

/// Confirms an album or selection export before requesting any originals.
class PhotosArchiveSave extends StatefulWidget {
  /// Creates the confirmation for the current album or selection.
  const PhotosArchiveSave({
    this.albumId,
    this.assets,
    required this.title,
    required this.client,
    required this.dialog,
    required this.isCurrent,
    required this.close,
    required this.fills,
    super.key,
  }) : assert((albumId == null) != (assets == null));

  /// Global album identifier.
  final String? albumId;

  /// Snapshot of the selected global asset IDs for a Library export.
  final List<String>? assets;

  /// Heading shown above the confirmation.
  final String title;

  /// Client bound to this view and session.
  final OwnerAlbumContentsClient client;

  /// Host-provided Files picker.
  final SaveDialog dialog;

  /// Whether the account and view are still active.
  final bool Function() isCurrent;

  /// Returns to the previous view and cancels pending work.
  final VoidCallback close;

  /// Whether this view owns the page scroll.
  final bool fills;

  @override
  State<PhotosArchiveSave> createState() => _PhotosArchiveSaveState();
}

class _PhotosArchiveSaveState extends State<PhotosArchiveSave> {
  final _transfer = ThumbnailTransfer();
  _Said? _progress;
  _Said? _result;

  bool get _active => mounted && !_transfer.isCancelled && widget.isCurrent();

  @override
  void dispose() {
    _transfer.cancel();
    super.dispose();
  }

  Future<void> _save() async {
    if (!_active || _progress != null) return;
    setState(() => _progress = (says) => says.preparing);
    _Said message;
    try {
      message = await _stage(widget.dialog);
    } on Object {
      message = (says) => says.failed;
    }
    if (_active) setState(() => _result = message);
  }

  Future<_Said> _stage(SaveDialog dialog) async {
    final scratch = await dialog.createScratchDirectory();
    try {
      if (!_active) return (ArchiveWords says) => says.cancelled;
      void progress(int items, int bytes) {
        if (_active) {
          setState(
            () =>
                _progress = (says) =>
                    says.downloading(items, (bytes / 1000000).ceil()),
          );
        }
      }

      final assets = widget.assets;
      final stream = assets == null
          ? await widget.client.albumArchive(
              widget.albumId!,
              transfer: _transfer,
              onPlan: progress,
            )
          : await widget.client.selectionArchive(
              assets,
              transfer: _transfer,
              onPlan: progress,
            );
      if (stream == null) return (ArchiveWords says) => says.nothing;
      final name = archiveFileName(
        widget.assets == null ? widget.title : null,
        DateTime.now(),
      );
      final file = File('${scratch.path}/$name');
      final sink = file.openWrite();
      try {
        await sink.addStream(stream);
      } finally {
        await sink.close();
      }
      // The Photos ZIP writer finishes with a comment-free end record.
      final size = await file.length();
      if (size < 22 ||
          !listEquals(
            await file
                .openRead(size - 22, size - 18)
                .expand((chunk) => chunk)
                .toList(),
            [80, 75, 5, 6],
          )) {
        throw const FormatException('Incomplete ZIP');
      }
      if (!_active) return (ArchiveWords says) => says.cancelled;
      setState(() => _progress = (says) => says.chooseWhere(name));
      final saved = dialog is PhotosArchivePanel
          ? await dialog.save(
              sourcePath: file.path,
              isCurrent: () => _active,
              message: ArchiveWords.of(context).newName,
            )
          : await dialog.save(sourcePath: file.path);
      return (ArchiveWords says) => saved ? says.saved : says.cancelled;
    } finally {
      try {
        await scratch.delete(recursive: true);
      } on FileSystemException {
        // The system can evict the cache independently of the picker.
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final says = ArchiveWords.of(context);
    final ready = _progress == null;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return AlbumPage(
      fills: widget.fills,
      bar: StubePageBar(
        primary: widget.fills,
        title: widget.title,
        backLabel: widget.assets == null
            ? says.backToAlbum
            : says.backToSelection,
        onBack: widget.close,
        actions: const [],
      ),
      children: [
        Padding(
          padding: AlbumPage.inset(context),
          child: Column(
            spacing: tokens.space3,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                LibraryWords.of(context).action(archiveKind(widget.dialog)),
                style: Theme.of(context).textTheme.titleMedium,
              ),
              Semantics(
                liveRegion: true,
                child: Text(
                  (_result ?? _progress)?.call(says) ??
                      says.question(widget.assets?.length),
                ),
              ),
              Wrap(
                spacing: tokens.space2,
                children: [
                  TextButton(
                    autofocus: true,
                    onPressed: widget.close,
                    child: Text(_result == null ? says.cancel : says.done),
                  ),
                  if (ready)
                    FilledButton(
                      onPressed: () => unawaited(_save()),
                      child: Text(says.prepare),
                    ),
                ],
              ),
            ],
          ),
        ),
      ],
    );
  }
}
