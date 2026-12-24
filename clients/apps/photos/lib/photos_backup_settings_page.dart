import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/automatic_backup.dart';
import 'backup/backup_policy.dart';
import 'photos_backup_album_choice.dart';
import 'photos_backup_network_choice.dart';

/// What a set-up phone backs up, and when.
@immutable
final class PhotosBackupChoices {
  /// The choices.
  const PhotosBackupChoices({
    this.albums,
    this.cellular = CellularUse.never,
    this.onlyWhileCharging = false,
    this.off = false,
    this.phoneAlbums,
  });

  /// The picked albums' ids, or null for all photos.
  final Set<String>? albums;

  /// The mobile data a backup may use.
  final CellularUse cellular;

  /// Back up only while the phone charges.
  final bool onlyWhileCharging;

  /// Whether backup is turned off.
  final bool off;

  /// What the person chose about phone albums in Stube, or null while they have not.
  final bool? phoneAlbums;

  /// Whether phone albums are to appear in Stube: without a choice of the person, they do with
  /// picked albums and do not with all photos.
  bool get phoneAlbumsOn => phoneAlbums ?? albums != null;

  /// These choices with what is given changed; [albums] is a function so that null can be said.
  PhotosBackupChoices copyWith({
    Set<String>? Function()? albums,
    CellularUse? cellular,
    bool? onlyWhileCharging,
    bool? off,
    bool? phoneAlbums,
  }) => PhotosBackupChoices(
    albums: albums == null ? this.albums : albums(),
    cellular: cellular ?? this.cellular,
    onlyWhileCharging: onlyWhileCharging ?? this.onlyWhileCharging,
    off: off ?? this.off,
    phoneAlbums: phoneAlbums ?? this.phoneAlbums,
  );

  @override
  bool operator ==(Object other) =>
      other is PhotosBackupChoices &&
      (albums == null) == (other.albums == null) &&
      setEquals(albums, other.albums) &&
      cellular == other.cellular &&
      onlyWhileCharging == other.onlyWhileCharging &&
      off == other.off &&
      phoneAlbumsOn == other.phoneAlbumsOn;

  @override
  int get hashCode => Object.hash(
    albums?.length,
    cellular,
    onlyWhileCharging,
    off,
    phoneAlbumsOn,
  );
}

/// What the settings of a set-up backup read and change.
final class PhotosBackupSettings {
  /// Settings over the phone's [albums].
  const PhotosBackupSettings({
    required this.albums,
    required this.read,
    required this.save,
    required this.turnOff,
    required this.turnOn,
    this.scheduleFailure,
  });

  /// The phone's albums to pick from.
  final BackupSetupAlbums albums;

  /// The choices as saved.
  final Future<PhotosBackupChoices> Function() read;

  /// Saves the albums and rules. False when they are saved but something already under way may
  /// still finish; a throw means they could not be saved.
  final Future<bool> Function(PhotosBackupChoices choices) save;

  /// Turns backup off. False and a throw as for [save].
  final Future<bool> Function() turnOff;

  /// The last scheduling error, independent of uploads in progress.
  final ScheduleFailure? Function()? scheduleFailure;

  /// Turns backup on again.
  final Future<void> Function() turnOn;
}

enum _Outcome {
  none,
  busy,
  saved,
  late,
  scheduleFailure,
  cancelFailure,
  failed,
}

/// The settings of this phone's backup (mobile-apps A36): what is backed up, over which network,
/// whether only while charging, and turning backup off. The rules are saved when the person
/// presses "Save"; turning off and on applies at once. Nothing is deleted by any of it.
///
/// It is a page body: put it under a `Scaffold`.
class PhotosBackupSettingsPage extends StatefulWidget {
  /// Creates the settings.
  const PhotosBackupSettingsPage({required this.settings, super.key});

  /// What is read and saved.
  final PhotosBackupSettings settings;

  @override
  State<PhotosBackupSettingsPage> createState() =>
      _PhotosBackupSettingsPageState();
}

class _PhotosBackupSettingsPageState extends State<PhotosBackupSettingsPage> {
  PhotosBackupChoices? _saved;
  var _choices = const PhotosBackupChoices();
  var _unreadable = false;
  var _outcome = _Outcome.none;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    setState(() {
      _saved = null;
      _unreadable = false;
    });
    PhotosBackupChoices? saved;
    try {
      saved = await widget.settings.read();
    } on Object {
      // Said below.
    }
    if (!mounted) return;
    setState(() {
      _saved = saved;
      _unreadable = saved == null;
      if (saved != null) _choices = saved;
    });
  }

  bool get _noAlbum => _choices.albums?.isEmpty ?? false;

  /// Runs [change]; once it went through, [then] is what is saved.
  Future<void> _apply(
    Future<bool> Function() change,
    PhotosBackupChoices then,
  ) async {
    setState(() => _outcome = _Outcome.busy);
    _Outcome outcome;
    final scheduleFailure = widget.settings.scheduleFailure;
    try {
      if (!await change()) {
        outcome = _Outcome.late;
      } else {
        outcome = switch (scheduleFailure?.call()) {
          ScheduleFailure.cancel => _Outcome.cancelFailure,
          ScheduleFailure.schedule => _Outcome.scheduleFailure,
          null => _Outcome.saved,
        };
      }
    } on Object {
      outcome = _Outcome.failed;
    }
    if (!mounted) return;
    setState(() {
      _outcome = outcome;
      if (outcome != _Outcome.failed) _saved = _choices = then;
    });
  }

  void _change(PhotosBackupChoices choices) => setState(() {
    _choices = choices;
    _outcome = _Outcome.none;
  });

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
    final saved = _saved;
    if (saved == null) {
      return const StubeLoading(label: 'Reading your backup settings');
    }
    final busy = _outcome == _Outcome.busy;
    final said = Semantics(
      liveRegion: true,
      child: switch (_outcome) {
        _Outcome.none || _Outcome.busy => const SizedBox.shrink(),
        _Outcome.saved => const StubeMessageBlock.info(
          message: 'Saved. Nothing was deleted.',
        ),
        _Outcome.cancelFailure => const StubeMessageBlock.info(
          message: 'The phone could not cancel scheduled work. Photos will try again next time it starts.',
        ),
        _Outcome.scheduleFailure => const StubeMessageBlock.info(
          message: 'Saved, but the phone could not schedule automatic backup. Use “Back up now” on Backup.',
        ),
        _Outcome.late => const StubeMessageBlock.info(
          message:
              'Saved. An upload that was already under way may still '
              'finish.',
        ),
        _Outcome.failed => const StubeMessageBlock.error(
          message: 'That could not be saved. Try again.',
        ),
      },
    );
    if (saved.off) {
      return StubeActionPage(
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Semantics(
              liveRegion: true,
              child: const StubeMessageBlock.info(
                message:
                    'Backup is off. What is on your server and on this phone '
                    'stays.',
              ),
            ),
            // That it was saved and nothing deleted is what the sentence above says.
            if (_outcome != _Outcome.saved) said,
          ],
        ),
        actions: <Widget>[
          FilledButton(
            key: const ValueKey('photos-backup-settings-turn-on'),
            onPressed: busy
                ? null
                : () => _apply(() async {
                    await widget.settings.turnOn();
                    return true;
                  }, saved.copyWith(off: false)),
            child: const Text('Turn backup on'),
          ),
        ],
      );
    }
    return StubeActionPage(
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          PhotosBackupAlbumChoice(
            albums: widget.settings.albums,
            picked: _choices.albums,
            onChanged: busy
                ? null
                : (picked) => _change(_choices.copyWith(albums: () => picked)),
          ),
          StubeSettingsGroup(
            title: 'Albums in Stube',
            children: <Widget>[
              StubeSwitchTile(
                title: 'Create my phone albums in Stube',
                subtitle: 'Photos are only added. Nothing in Stube is deleted.',
                value: _choices.phoneAlbumsOn,
                onChanged: busy
                    ? null
                    : (on) => _change(_choices.copyWith(phoneAlbums: on)),
              ),
            ],
          ),
          PhotosBackupNetworkChoice(
            value: _choices.cellular,
            onChanged: busy
                ? null
                : (value) => _change(_choices.copyWith(cellular: value)),
          ),
          StubeSettingsGroup(
            title: 'Power',
            children: <Widget>[
              StubeSwitchTile(
                title: 'Only while charging',
                value: _choices.onlyWhileCharging,
                onChanged: busy
                    ? null
                    : (on) => _change(_choices.copyWith(onlyWhileCharging: on)),
              ),
            ],
          ),
          SizedBox(height: tokens.space4),
          TextButton(
            key: const ValueKey('photos-backup-settings-turn-off'),
            onPressed: busy
                ? null
                : () => _apply(
                    widget.settings.turnOff,
                    saved.copyWith(off: true),
                  ),
            child: const Text('Turn off backup'),
          ),
        ],
      ),
      // What a press said stays beside the button, however long the albums are.
      actions: <Widget>[
        if (_noAlbum)
          const StubeMessageBlock.info(message: 'Pick at least one album.'),
        said,
        FilledButton(
          key: const ValueKey('photos-backup-settings-save'),
          onPressed: busy || _noAlbum || _choices == saved
              ? null
              : () {
                  final choices = _choices;
                  unawaited(
                    _apply(() => widget.settings.save(choices), choices),
                  );
                },
          child: Text(busy ? 'Saving…' : 'Save'),
        ),
      ],
    );
  }
}
