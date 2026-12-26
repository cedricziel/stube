import 'dart:async';
import 'dart:io';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:material_ui/material_ui.dart';
import 'package:stube_core/stube_core.dart';
import 'package:stube_module/stube_module.dart' show SaveDialog;
import 'package:stube_ui/stube_ui.dart';

import 'album_page.dart';

/// Confirms a whole-album export before requesting any originals.
class AlbumSave extends StatefulWidget {
  /// Creates the confirmation for the current album.
  const AlbumSave({
    required this.albumId,
    required this.title,
    required this.client,
    required this.dialog,
    required this.isCurrent,
    required this.close,
    required this.fills,
    super.key,
  });

  /// Global album identifier.
  final String albumId;

  /// Album name shown above the confirmation.
  final String title;

  /// Client bound to this view and session.
  final OwnerAlbumContentsClient client;

  /// Host-provided Files picker.
  final SaveDialog dialog;

  /// Whether the account and album are still active.
  final bool Function() isCurrent;

  /// Returns to the album and cancels pending work.
  final VoidCallback close;

  /// Whether this view owns the page scroll.
  final bool fills;

  @override
  State<AlbumSave> createState() => _AlbumSaveState();
}

class _AlbumSaveState extends State<AlbumSave> {
  final _transfer = ThumbnailTransfer();
  String? _progress;
  String? _result;

  bool get _active => mounted && !_transfer.isCancelled && widget.isCurrent();

  @override
  void dispose() {
    _transfer.cancel();
    super.dispose();
  }

  Future<void> _save() async {
    if (!_active || _progress != null) return;
    setState(() => _progress = 'Preparing ZIP…');
    String message;
    try {
      message = await _stage(widget.dialog);
    } on Object {
      message = 'Could not save the ZIP. Check album access, your connection and free space, then try again.';
    }
    if (_active) setState(() => _result = message);
  }

  Future<String> _stage(SaveDialog dialog) async {
    final scratch = await dialog.createScratchDirectory();
    try {
      if (!_active) return 'Save cancelled';
      final stream = await widget.client.albumArchive(
        widget.albumId,
        transfer: _transfer,
        onPlan: (items, bytes) {
          if (_active) {
            setState(
              () => _progress =
                  'Downloading ${AlbumPage.count(items)} (about ${(bytes / 1000000).ceil()} MB)…',
            );
          }
        },
      );
      if (stream == null) return 'Nothing to save in this album.';
      final file = File('${scratch.path}/Photos.zip');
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
      if (!_active) return 'Save cancelled';
      setState(() => _progress = 'Choose a destination in Files.');
      return await dialog.save(sourcePath: file.path)
          ? 'ZIP saved. Look for _stube-skipped.txt inside to see if Photos skipped any items.'
          : 'Save cancelled';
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
    final ready = _progress == null;
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return AlbumPage(
      fills: widget.fills,
      bar: StubePageBar(
        primary: widget.fills,
        title: widget.title,
        backLabel: 'Back to album',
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
                'Save ZIP to Files',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              Semantics(
                liveRegion: true,
                child: Text(
                  _result ?? _progress ?? 'Save the entire album as Photos.zip. Originals may include location data. The ZIP includes a note if any items are skipped.',
                ),
              ),
              Wrap(
                spacing: tokens.space2,
                children: [
                  TextButton(
                    autofocus: true,
                    onPressed: widget.close,
                    child: Text(_result == null ? 'Cancel' : 'Done'),
                  ),
                  if (ready)
                    FilledButton(
                      onPressed: () => unawaited(_save()),
                      child: const Text('Prepare ZIP'),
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
