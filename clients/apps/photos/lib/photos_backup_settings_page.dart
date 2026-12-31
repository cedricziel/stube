import 'dart:async';

import 'package:flutter/foundation.dart' show setEquals;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/automatic_backup.dart';
import 'backup/backup_policy.dart';
import 'device_word.dart';
import 'photos_backup_album_choice.dart';
import 'photos_backup_automatic_tile.dart';
import 'texts/backup_rules_words.dart';
import 'texts/backup_rules_words_en.dart';
import 'texts/photos_texts.dart';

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
    this.showSettings,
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

  /// Opens the app's page in the phone's settings.
  final Future<void> Function()? showSettings;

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

  PhotosTexts get _says => PhotosTexts.of(context);

  BackupRulesWords get _rules => _says.backupWords.rules;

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
    final says = _says;
    return _ask(
      title: says.shareNewPhotosQuestion,
      words: shared == null
          ? says.sharingUnknown
          : [
              for (final album in shared)
                _rules.isShared(
                  album.title,
                  household: album.household,
                  people: album.people,
                ),
              says.newPhoneAlbumPhotosShared,
            ].join(' '),
      confirm: _rules.turnOn,
    );
  }

  Future<void> _turnOff(PhotosBackupChoices saved) async {
    final sure = await _ask(
      title: _says.turnOffBackupQuestion,
      words: _says.turnOffBackupMeaning,
      confirm: _says.turnOff,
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
        builder: (context) => StubeTranslated(
          child: Builder(
            builder: (context) => StubeConfirmDialog(
              title: title,
              body: Text(words),
              cancelLabel: StubeTexts.of(context).cancel,
              confirmLabel: confirm,
              onCancel: () => Navigator.pop(context, false),
              onConfirm: () => Navigator.pop(context, true),
            ),
          ),
        ),
      ) ??
      false;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final says = _says;
    if (_unreadable) {
      return Padding(
        padding: EdgeInsets.all(tokens.space4),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            StubeMessageBlock.error(message: _rules.unreadable),
            TextButton(
              key: const ValueKey('photos-backup-settings-read-again'),
              onPressed: _read,
              child: Text(says.tryAgain),
            ),
          ],
        ),
      );
    }
    final saved = _saved;
    if (saved == null) {
      return StubeLoading(label: says.readingSettings);
    }
    final busy = _outcome == _Outcome.busy;
    final failure = widget.settings.scheduleFailure?.call();
    final said = Semantics(
      liveRegion: true,
      child: switch (_outcome) {
        _Outcome.none || _Outcome.busy => const SizedBox.shrink(),
        _Outcome.saved when failure == null => const SizedBox.shrink(),
        _Outcome.saved || _Outcome.late => ScheduleNote(
          failure: failure,
          showSettings: widget.settings.showSettings,
          message: [
            says.saved,
            if (_outcome == _Outcome.late) _rules.mayStillFinish,
            ?switch (failure) {
              null => null,
              final failure => _rules.scheduleFailed(failure, deviceWord()),
            },
          ].join(' '),
        ),
        _Outcome.failed => StubeMessageBlock.error(message: _rules.notSaved),
      },
    );
    if (saved.off) {
      return StubeActionPage(
        body: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Semantics(
              liveRegion: true,
              child: StubeMessageBlock.info(message: says.backupOff),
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
            child: Text(says.turnBackupOn),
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
            title: says.albumsInStube,
            card: true,
            children: <Widget>[
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  StubeSwitchTile(
                    title: says.createPhoneAlbums,
                    subtitle: says.onlyAdded,
                    value: on,
                    onChanged: busy
                        ? null
                        : (next) => unawaited(_phoneAlbums(saved, next)),
                  ),
                  if (on)
                    if (_shared case final shared?)
                      SharedPhoneAlbumsNotice(
                        shared,
                        divided: true,
                        words: _rules,
                      ),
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
                title: says.turnOffBackup,
                value: says.backedUpStays,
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
  const SharedPhoneAlbumsNotice(
    this.shared, {
    this.divided = false,
    this.words = const EnglishBackupRulesWords(),
    super.key,
  });

  /// The words, in the screen's language.
  final BackupRulesWords words;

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
        final notice = Padding(
          padding:
              EdgeInsets.symmetric(horizontal: tokens.space4) +
              (divided
                  ? EdgeInsets.symmetric(vertical: tokens.space3)
                  : EdgeInsets.zero),
          child: read.hasError
              ? StubeMessageBlock.error(
                  plain: true,
                  message: words.couldNotCheckShared,
                )
              : StubeMessageBlock.info(
                  plain: true,
                  message: [
                    for (final album in albums)
                      words.isShared(
                        album.title,
                        household: album.household,
                        people: album.people,
                      ),
                    words.newFromTheseAreShared,
                  ].join('\n'),
                ),
        );
        if (!divided) return notice;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[const Divider(height: 1), notice],
        );
      },
    );
  }
}
