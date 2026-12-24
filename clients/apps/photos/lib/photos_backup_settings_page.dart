import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_backup_album_choice.dart';

/// What the settings of a set-up backup read and change.
final class PhotosBackupAlbumSettings {
  /// Settings over the phone's [albums].
  const PhotosBackupAlbumSettings({
    required this.albums,
    required this.read,
    required this.save,
  });

  /// The phone's albums to pick from.
  final BackupSetupAlbums albums;

  /// The picked albums' ids as saved, or null for all photos.
  final Future<Set<String>?> Function() read;

  /// Saves the choice. False when it is saved but something already under way may still finish;
  /// a throw means it could not be saved.
  final Future<bool> Function(Set<String>? albums) save;
}

enum _Saving { no, yes, done, late, failed }

/// The settings of this phone's backup (mobile-apps A36): what is backed up. Nothing is saved
/// until the person presses "Save".
///
/// It is a page body: put it under a `Scaffold`.
class PhotosBackupSettingsPage extends StatefulWidget {
  /// Creates the settings.
  const PhotosBackupSettingsPage({required this.settings, super.key});

  /// What is read and saved.
  final PhotosBackupAlbumSettings settings;

  @override
  State<PhotosBackupSettingsPage> createState() =>
      _PhotosBackupSettingsPageState();
}

class _PhotosBackupSettingsPageState extends State<PhotosBackupSettingsPage> {
  var _loaded = false;
  var _unreadable = false;
  Set<String>? _saved;
  Set<String>? _picked;
  var _saving = _Saving.no;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    setState(() {
      _loaded = false;
      _unreadable = false;
    });
    Set<String>? saved;
    var unreadable = false;
    try {
      saved = await widget.settings.read();
    } on Object {
      unreadable = true;
    }
    if (!mounted) return;
    setState(() {
      _loaded = !unreadable;
      _unreadable = unreadable;
      _saved = _picked = saved;
    });
  }

  bool get _noAlbum => _picked?.isEmpty ?? false;

  bool get _changed => (_picked == null) != (_saved == null)
      ? true
      : !setEquals(_picked, _saved);

  Future<void> _save() async {
    final picked = _picked;
    setState(() => _saving = _Saving.yes);
    var outcome = _Saving.done;
    try {
      if (!await widget.settings.save(picked)) outcome = _Saving.late;
    } on Object {
      outcome = _Saving.failed;
    }
    if (!mounted) return;
    setState(() {
      _saving = outcome;
      if (outcome != _Saving.failed) _saved = picked;
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    if (_unreadable) {
      return Padding(
        padding: EdgeInsets.all(tokens.space4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            const StubeMessageBlock.error(
              message: 'Your backup settings could not be read.',
            ),
            TextButton(
              key: const ValueKey('photos-backup-settings-read-again'),
              onPressed: _read,
              child: const Text('Try again'),
            ),
          ],
        ),
      );
    }
    if (!_loaded) {
      return const StubeLoading(label: 'Reading your backup settings');
    }
    final saving = _saving == _Saving.yes;
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          PhotosBackupAlbumChoice(
            albums: widget.settings.albums,
            picked: _picked,
            onChanged: saving
                ? null
                : (picked) => setState(() {
                    _picked = picked;
                    _saving = _Saving.no;
                  }),
          ),
          if (_noAlbum)
            const StubeMessageBlock.info(message: 'Pick at least one album.'),
          SizedBox(height: tokens.space4),
          Semantics(
            liveRegion: true,
            child: switch (_saving) {
              _Saving.no || _Saving.yes => const SizedBox.shrink(),
              _Saving.done => const StubeMessageBlock.info(
                message: 'Saved. Nothing was deleted.',
              ),
              _Saving.late => const StubeMessageBlock.info(
                message:
                    'Saved. An upload that was already under way may still '
                    'finish.',
              ),
              _Saving.failed => const StubeMessageBlock.error(
                message: 'Your choice could not be saved. Try again.',
              ),
            },
          ),
        ],
      ),
      actions: <Widget>[
        FilledButton(
          key: const ValueKey('photos-backup-settings-save'),
          onPressed: saving || _noAlbum || !_changed ? null : _save,
          child: Text(saving ? 'Saving…' : 'Save'),
        ),
      ],
    );
  }
}
