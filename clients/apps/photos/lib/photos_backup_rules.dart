import 'dart:async';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/automatic_backup.dart';
import 'backup/library_source.dart' show LibraryAlbum;
import 'device_word.dart';
import 'photos_backup_album_choice.dart';
import 'photos_backup_automatic_tile.dart';
import 'photos_backup_network_choice.dart';
import 'photos_backup_settings_page.dart';
import 'texts/backup_rules_words.dart';
import 'texts/photos_texts.dart';

/// Where a set-up backup saves to, when it runs and what it takes, on the Backup screen. Each change is saved
/// as it is made.
class PhotosBackupRules extends StatefulWidget {
  /// Creates the rules over [settings].
  const PhotosBackupRules({
    required this.settings,
    this.folder,
    this.onChanging,
    this.onChanged,
    super.key,
  });

  /// What is read and saved.
  final PhotosBackupSettings settings;

  /// The name of this phone's folder as it was set up, or null when it is not known.
  final String? folder;

  /// A change is about to be saved.
  final VoidCallback? onChanging;

  /// A change was saved, or failed with something of it perhaps written.
  final VoidCallback? onChanged;

  @override
  State<PhotosBackupRules> createState() => _PhotosBackupRulesState();
}

class _PhotosBackupRulesState extends State<PhotosBackupRules> {
  PhotosBackupChoices? _choices;

  // What is on disk, which stays in force while nothing is switched on.
  PhotosBackupChoices? _saved;

  // The one album backup still takes, once nothing is switched on; null when it cannot be
  // named.
  Future<String?>? _kept;
  var _unreadable = false;
  var _saving = false;
  String? _said;

  // The refusal [_said] is about, if it is about one.
  ScheduleFailure? _saidFailure;
  var _failed = false;
  Future<List<SharedPhoneAlbum>>? _shared;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  void _askShared() {
    final sharedWith = widget.settings.sharedWith;
    _shared = sharedWith == null ? null : (Future.sync(sharedWith)..ignore());
  }

  Future<void> _read() async {
    setState(() => _unreadable = false);
    PhotosBackupChoices? read;
    try {
      read = await widget.settings.read();
    } on Object {
      // Said below.
    }
    if (!mounted) return;
    setState(() {
      _choices = _saved = read;
      _unreadable = read == null;
      _askShared();
    });
  }

  Future<void> _changeRules(
    PhotosBackupChoices Function(PhotosBackupChoices choices) change,
  ) => _change(
    change,
    (next) => widget.settings.saveRules(
      cellular: next.cellular,
      onlyWhileCharging: next.onlyWhileCharging,
      includeVideos: next.includeVideos,
    ),
  );

  Future<void> _change(
    PhotosBackupChoices Function(PhotosBackupChoices choices) change,
    Future<bool> Function(PhotosBackupChoices next) write,
  ) async {
    setState(() {
      _choices = change(_choices!);
      _saving = true;
      _said = null;
      _failed = false;
    });
    widget.onChanging?.call();
    PhotosBackupChoices? now;
    var settled = true;
    var failed = false;
    try {
      // Over what is saved now, so nothing changed elsewhere is written back.
      final next = change(await widget.settings.read());
      settled = await write(next);
      now = next;
    } on Object {
      failed = true;
      try {
        now = await widget.settings.read();
      } on Object {
        // Shown as unreadable.
      }
    }
    if (!mounted) return;
    setState(() {
      _choices = _saved = now;
      _unreadable = now == null;
      _saving = false;
      _failed = failed;
      // Who sees the albums depends on which ones backup fills now.
      _askShared();
      _said = failed ? null : _after(settled);
    });
    widget.onChanged?.call();
  }

  // What is said after a change that was saved.
  String? _after(bool settled) {
    final words = PhotosTexts.of(context).backupWords.rules;
    _saidFailure = null;
    if (!settled) return words.mayStillFinish;
    final failure = _saidFailure = widget.settings.scheduleFailure?.call();
    return failure == null ? null : words.scheduleFailed(failure, deviceWord());
  }

  // Selected albums with none picked is shown, and not saved.
  static bool _noAlbum(PhotosBackupChoices choices) =>
      (choices.albums?.isEmpty ?? false) && choices.sharedAlbums.isEmpty;

  Future<void> _pick(PhotosBackupChoices next) async {
    setState(() {
      _said = null;
      _failed = false;
      if (_noAlbum(next)) {
        _choices = next;
        _kept = _onlySaved()..ignore();
      }
    });
    if (_noAlbum(next)) return;
    setState(() => _saving = true);
    if (!await _mayFill(next)) {
      if (mounted) setState(() => _saving = false);
      return;
    }
    await _change(
      (c) => c.copyWith(
        albums: () => next.albums,
        sharedAlbums: next.sharedAlbums,
      ),
      (n) => widget.settings.saveAlbums(n.albums, n.sharedAlbums),
    );
  }

  /// The name of the one album that is saved as backed up.
  Future<String?> _onlySaved() async {
    final saved = _saved!;
    final ids = {...?saved.albums, ...saved.sharedAlbums};
    if (ids.length != 1) return null;
    final albums = widget.settings.albums;
    final all = [...await albums.list(), ...?await _listed(albums.shared)];
    for (final album in all) {
      if (album.id == ids.single && album.name.isNotEmpty) return album.name;
    }
    return null;
  }

  static Future<List<LibraryAlbum>?> _listed(
    Future<List<LibraryAlbum>?> Function()? list,
  ) async => list == null ? null : await list();

  // Nothing is switched on: says what backup takes until something is.
  Widget _nothingOn(bool folders, BackupRulesWords words) {
    // All photos is what is saved: it stays, and there is nothing to name.
    if (_saved?.albums == null) {
      return StubeMessageBlock.info(
        message: words.switchOneOn(folders: folders),
      );
    }
    return FutureBuilder<String?>(
      future: _kept,
      builder: (context, kept) => StubeMessageBlock.info(
        message: words.stillUses(kept.data, folders: folders),
      ),
    );
  }

  /// Whether [next] may be saved: yes where it starts to fill no shared album, and otherwise
  /// what the person answers.
  Future<bool> _mayFill(PhotosBackupChoices next) async {
    final ask = widget.settings.newlyShared;
    if (ask == null) return true;
    List<SharedPhoneAlbum>? shared;
    try {
      shared = await ask(next.albums, next.sharedAlbums);
    } on Object {
      // Asked about below.
    }
    if (!mounted) return false;
    if (shared != null && shared.isEmpty) return true;
    final words = PhotosTexts.of(context).backupWords.rules;
    final says = shared == null
        ? words.couldNotCheckFill
        : [
            for (final album in shared)
              words.willBeShared(
                album.title,
                household: album.household,
                people: album.people,
              ),
            words.newAreShared,
          ].join('\n');
    return await showStubeDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            scrollable: true,
            content: Text(says),
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: Text(words.cancel),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: Text(words.turnOn),
              ),
            ],
          ),
        ) ??
        false;
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final choices = _choices;
    final words = PhotosTexts.of(context).backupWords.rules;
    final folders = defaultTargetPlatform != TargetPlatform.iOS;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (widget.folder case final folder?)
          StubeSettingsGroup(
            title: words.savesTo,
            children: <Widget>[
              // What was set up: a folder moved in Files since is not followed here.
              ListTile(title: Text('Photos/$folder')),
            ],
          ),
        if (_unreadable) ...<Widget>[
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: StubeMessageBlock.error(message: words.unreadable),
          ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey('photos-backup-rules-read-again'),
              onPressed: _read,
              child: Text(words.tryAgain),
            ),
          ),
        ] else if (choices != null) ...<Widget>[
          PhotosBackupNetworkChoice(
            words: words,
            value: choices.cellular,
            onChanged: _saving
                ? null
                : (value) => _changeRules((c) => c.copyWith(cellular: value)),
          ),
          StubeSettingsGroup(
            title: words.whenToBackUp,
            children: <Widget>[
              StubeSwitchTile(
                title: words.onlyWhileCharging,
                value: choices.onlyWhileCharging,
                onChanged: _saving
                    ? null
                    : (on) => _changeRules(
                        (c) => c.copyWith(onlyWhileCharging: on),
                      ),
              ),
              StubeSwitchTile(
                title: words.includeVideos,
                subtitle: words.videosStay,
                value: choices.includeVideos,
                onChanged: _saving
                    ? null
                    : (on) =>
                          _changeRules((c) => c.copyWith(includeVideos: on)),
              ),
            ],
          ),
          PhotosBackupAlbumChoice(
            albums: widget.settings.albums,
            words: words,
            title: words.onThisDevice(deviceWord(), folders: folders),
            folders: folders,
            switches: true,
            picked: choices.albums,
            onChanged: _saving
                ? null
                : (picked) =>
                      unawaited(_pick(choices.copyWith(albums: () => picked))),
            sharedPicked: choices.sharedAlbums,
            onSharedChanged: _saving
                ? null
                : (shared) =>
                      unawaited(_pick(choices.copyWith(sharedAlbums: shared))),
          ),
          if (_noAlbum(choices)) _nothingOn(folders, words),
          if (choices.phoneAlbumsOn)
            if (_shared case final shared?)
              SharedPhoneAlbumsNotice(shared, words: words),
          Semantics(
            liveRegion: true,
            child: _failed
                ? StubeMessageBlock.error(message: words.notSaved)
                : _said == null
                ? const SizedBox.shrink()
                : ScheduleNote(
                    message: _said!,
                    failure: _saidFailure,
                    showSettings: widget.settings.showSettings,
                  ),
          ),
        ],
      ],
    );
  }
}
