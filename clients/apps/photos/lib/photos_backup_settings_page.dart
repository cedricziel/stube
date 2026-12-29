import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/automatic_backup.dart';
import 'backup/backup_policy.dart';
import 'device_word.dart';
import 'photos_backup_album_choice.dart';
import 'photos_backup_automatic_tile.dart';

/// What a set-up phone backs up, and when.
@immutable
final class PhotosBackupChoices {
  /// The choices.
  const PhotosBackupChoices({
    this.albums,
    this.sharedAlbums = const {},
    this.cellular = CellularUse.never,
    this.onlyWhileCharging = false,
    this.includeVideos = true,
    this.off = false,
    this.phoneAlbums,
  });

  /// The picked albums' ids, or null for all photos.
  final Set<String>? albums;

  /// The ticked iCloud Shared Albums' ids.
  final Set<String> sharedAlbums;

  /// The mobile data a backup may use.
  final CellularUse cellular;

  /// Back up only while the phone charges.
  final bool onlyWhileCharging;

  /// Whether videos are backed up.
  final bool includeVideos;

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
    Set<String>? sharedAlbums,
    CellularUse? cellular,
    bool? onlyWhileCharging,
    bool? includeVideos,
    bool? off,
    bool? phoneAlbums,
  }) => PhotosBackupChoices(
    albums: albums == null ? this.albums : albums(),
    sharedAlbums: sharedAlbums ?? this.sharedAlbums,
    cellular: cellular ?? this.cellular,
    onlyWhileCharging: onlyWhileCharging ?? this.onlyWhileCharging,
    includeVideos: includeVideos ?? this.includeVideos,
    off: off ?? this.off,
    phoneAlbums: phoneAlbums ?? this.phoneAlbums,
  );

  @override
  bool operator ==(Object other) =>
      other is PhotosBackupChoices &&
      (albums == null) == (other.albums == null) &&
      setEquals(albums, other.albums) &&
      setEquals(sharedAlbums, other.sharedAlbums) &&
      cellular == other.cellular &&
      onlyWhileCharging == other.onlyWhileCharging &&
      includeVideos == other.includeVideos &&
      off == other.off &&
      phoneAlbumsOn == other.phoneAlbumsOn;

  @override
  int get hashCode => Object.hash(
    albums?.length,
    sharedAlbums.length,
    cellular,
    onlyWhileCharging,
    includeVideos,
    off,
    phoneAlbumsOn,
  );
}

/// An album backup fills that others see: with the household, or with [people] people.
typedef SharedPhoneAlbum = ({String title, int people, bool household});

/// Who sees [album], as words after "with".
String sharedAlbumAudience(SharedPhoneAlbum album) => album.household
    ? 'your household'
    : album.people == 1
    ? '1 person'
    : '${album.people} people';

/// What the settings of a set-up backup read and change.
final class PhotosBackupSettings {
  /// Settings over the phone's [albums].
  const PhotosBackupSettings({
    required this.albums,
    required this.read,
    required this.save,
    required this.saveRules,
    required this.saveAlbums,
    required this.turnOff,
    required this.turnOn,
    this.scheduleFailure,
    this.sharedWith,
    this.newlyShared,
    this.sharedWithPhoneAlbums,
  });

  /// The phone's albums to pick from.
  final BackupSetupAlbums albums;

  /// The choices as saved.
  final Future<PhotosBackupChoices> Function() read;

  /// Saves the albums and rules. False when they are saved but something already under way may
  /// still finish; a throw means they could not be saved.
  final Future<bool> Function(PhotosBackupChoices choices) save;

  /// Saves when backup runs and whether it takes videos, and nothing else. False and a throw
  /// as for [save].
  final Future<bool> Function({
    required CellularUse cellular,
    required bool onlyWhileCharging,
    required bool includeVideos,
  })
  saveRules;

  /// Saves which albums are backed up, and nothing else. False and a throw as for [save].
  final Future<bool> Function(Set<String>? albums, Set<String> sharedAlbums)
  saveAlbums;

  /// The shared albums backup would fill with this choice and does not fill now. It throws
  /// when that cannot be found out. Null where there is no way to ask.
  final Future<List<SharedPhoneAlbum>> Function(
    Set<String>? albums,
    Set<String> sharedAlbums,
  )?
  newlyShared;

  /// The shared albums that turning phone albums on would fill. It throws when that cannot be
  /// found out. Null where there is no way to ask.
  final Future<List<SharedPhoneAlbum>> Function()? sharedWithPhoneAlbums;

  /// Turns backup off. False and a throw as for [save].
  final Future<bool> Function() turnOff;

  /// The albums backup fills that are shared. Null where there is no way to ask.
  final Future<List<SharedPhoneAlbum>> Function()? sharedWith;

  /// The last scheduling error, independent of uploads in progress.
  final ScheduleFailure? Function()? scheduleFailure;

  /// Turns backup on again.
  final Future<void> Function() turnOn;
}

enum _Outcome { none, busy, saved, late, failed }

/// The settings of this phone's backup (mobile-apps A36): phone albums in Stube, and turning
/// backup off. Everything applies at once; what would share photos or end the backup asks first.
/// Nothing is deleted by any of it. When it runs is on the Backup screen itself.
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
  Future<List<SharedPhoneAlbum>>? _shared;
  PhotosBackupChoices? _saved;
  var _unreadable = false;
  var _outcome = _Outcome.none;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  Future<void> _read() async {
    _askShared();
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
    });
  }

  /// Runs [change]; once it went through, [then] is what is saved.
  Future<void> _apply(
    Future<bool> Function() change,
    PhotosBackupChoices then,
  ) async {
    setState(() => _outcome = _Outcome.busy);
    var outcome = _Outcome.saved;
    try {
      if (!await change()) outcome = _Outcome.late;
    } on Object {
      outcome = _Outcome.failed;
    }
    if (!mounted) return;
    setState(() {
      _outcome = outcome;
      if (outcome != _Outcome.failed) _saved = then;
      // Who sees the albums depends on which ones backup fills now.
      _askShared();
    });
  }

  void _askShared() {
    final sharedWith = widget.settings.sharedWith;
    _shared = sharedWith == null ? null : (Future.sync(sharedWith)..ignore());
  }

  /// Saves the switch at once. Turning it on asks first where it would fill a shared album; a
  /// Cancel leaves the switch where it was.
  Future<void> _phoneAlbums(PhotosBackupChoices saved, bool on) async {
    final next = saved.copyWith(phoneAlbums: on);
    if (on && !await _mayShare()) return;
    if (!mounted) return;
    await _apply(() => widget.settings.save(next), next);
  }

  Future<bool> _mayShare() async {
    final ask = widget.settings.sharedWithPhoneAlbums;
    if (ask == null) return true;
    setState(() => _outcome = _Outcome.busy);
    List<SharedPhoneAlbum>? shared;
    try {
      shared = await ask();
    } on Object {
      // Asked about below.
    }
    if (!mounted) return false;
    setState(() => _outcome = _Outcome.none);
    if (shared != null && shared.isEmpty) return true;
    return _ask(
      title: 'Share new photos too?',
      words: shared == null
          ? 'Stube couldn’t check whether this fills a shared album. New '
                'photos in a shared album are shared automatically, with the '
                'location they carry.'
          : [
              for (final album in shared)
                '“${album.title}” is shared with ${sharedAlbumAudience(album)}.',
              'New photos from your phone albums will be shared '
                  'automatically, with the location they carry.',
            ].join(' '),
      confirm: 'Turn on',
    );
  }

  Future<void> _turnOff(PhotosBackupChoices saved) async {
    final sure = await _ask(
      title: 'Turn off backup?',
      words:
          'Nothing new is backed up from this ${deviceWord()}. What is on '
          'Stube and on this ${deviceWord()} stays.',
      confirm: 'Turn off',
    );
    if (!sure || !mounted) return;
    await _apply(widget.settings.turnOff, saved.copyWith(off: true));
  }

  Future<bool> _ask({
    required String title,
    required String words,
    required String confirm,
  }) async =>
      await showDialog<bool>(
        context: context,
        builder: (context) => StubeConfirmDialog(
          title: title,
          body: Text(words),
          confirmLabel: confirm,
          onCancel: () => Navigator.pop(context, false),
          onConfirm: () => Navigator.pop(context, true),
        ),
      ) ??
      false;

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
    final failure = widget.settings.scheduleFailure?.call();
    final said = Semantics(
      liveRegion: true,
      child: switch (_outcome) {
        _Outcome.none || _Outcome.busy => const SizedBox.shrink(),
        _Outcome.saved when failure == null => const SizedBox.shrink(),
        _Outcome.saved || _Outcome.late => StubeMessageBlock.info(
          message: [
            'Saved.',
            if (_outcome == _Outcome.late)
              'Something already being sent may still finish.',
            ?failure?.message,
          ].join(' '),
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
              child: StubeMessageBlock.info(
                message:
                    'Backup is off. What is on Stube and on this ${deviceWord()} '
                    'stays.',
              ),
            ),
            said,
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
    final on = saved.phoneAlbumsOn;
    return SingleChildScrollView(
      padding: EdgeInsets.all(tokens.space2),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          StubeSettingsGroup(
            title: 'Albums in Stube',
            card: true,
            children: <Widget>[
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  StubeSwitchTile(
                    title: 'Create my phone albums in Stube',
                    subtitle: 'Photos and videos are only added. Nothing in Stube is deleted.',
                    value: on,
                    onChanged: busy
                        ? null
                        : (next) => unawaited(_phoneAlbums(saved, next)),
                  ),
                  if (on)
                    if (_shared case final shared?)
                      SharedPhoneAlbumsNotice(shared, divided: true),
                ],
              ),
            ],
          ),
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: said,
          ),
          StubeSettingsGroup(
            card: true,
            children: <Widget>[
              StubeValueTile(
                key: const ValueKey('photos-backup-settings-turn-off'),
                title: 'Turn off backup',
                value: 'What is already backed up stays',
                destructive: true,
                onTap: busy ? null : () => unawaited(_turnOff(saved)),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

/// Says which of the albums backup fills others see, or that this could not be asked.
class SharedPhoneAlbumsNotice extends StatelessWidget {
  /// The notice over what is being read.
  const SharedPhoneAlbumsNotice(this.shared, {this.divided = false, super.key});

  /// Whether a line sets it off from a row above it.
  final bool divided;

  /// The albums that are shared.
  final Future<List<SharedPhoneAlbum>> shared;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return FutureBuilder<List<SharedPhoneAlbum>>(
      future: shared,
      builder: (context, read) {
        final albums = read.data ?? const [];
        if (!read.hasError && albums.isEmpty) return const SizedBox.shrink();
        final words = Padding(
          padding:
              EdgeInsets.symmetric(horizontal: tokens.space4) +
              (divided
                  ? EdgeInsets.symmetric(vertical: tokens.space3)
                  : EdgeInsets.zero),
          child: read.hasError
              ? const StubeMessageBlock.error(
                  plain: true,
                  message:
                      'Stube couldn’t check whether these albums are shared.',
                )
              : StubeMessageBlock.info(
                  plain: true,
                  message: [
                    for (final album in albums)
                      '“${album.title}” is shared with '
                          '${sharedAlbumAudience(album)}.',
                    'New photos from these albums are shared automatically, '
                        'with the location they carry.',
                  ].join('\n'),
                ),
        );
        if (!divided) return words;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[const Divider(height: 1), words],
        );
      },
    );
  }
}
