import 'dart:async';

import 'package:flutter/foundation.dart'
    show TargetPlatform, defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_backup_album_choice.dart';
import 'photos_backup_automatic_tile.dart';
import 'photos_backup_network_choice.dart';
import 'photos_backup_settings_page.dart';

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
  var _unreadable = false;
  var _saving = false;
  String? _said;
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
      _choices = read;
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
      _choices = now;
      _unreadable = now == null;
      _saving = false;
      _failed = failed;
      // Who sees the albums depends on which ones backup fills now.
      _askShared();
      _said = failed
          ? null
          : settled
          ? widget.settings.scheduleFailure?.call()?.message
          : 'An upload that was already under way may still finish.';
    });
    widget.onChanged?.call();
  }

  // Selected albums with none picked is shown, and not saved.
  static bool _noAlbum(PhotosBackupChoices choices) =>
      (choices.albums?.isEmpty ?? false) && choices.sharedAlbums.isEmpty;

  Future<void> _pick(PhotosBackupChoices next) async {
    setState(() {
      _said = null;
      _failed = false;
      if (_noAlbum(next)) _choices = next;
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
    final says = shared == null
        ? 'Stube couldn’t check whether this fills a shared album. Photos may '
              'be shared with others.'
        : [
            for (final album in shared)
              'Photos in “${album.title}” will be shared with '
                  '${sharedAlbumAudience(album)}.',
          ].join('\n');
    return await showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            scrollable: true,
            content: Text(says),
            actions: <Widget>[
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: const Text('Cancel'),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: const Text('Turn on'),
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
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (widget.folder case final folder?)
          StubeSettingsGroup(
            title: 'Saves to',
            children: <Widget>[
              // What was set up: a folder moved in Files since is not followed here.
              ListTile(title: Text('Set up to save to Photos/$folder')),
            ],
          ),
        if (_unreadable) ...<Widget>[
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: const StubeMessageBlock.error(
              message: 'Your backup settings could not be read.',
            ),
          ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: TextButton(
              key: const ValueKey('photos-backup-rules-read-again'),
              onPressed: _read,
              child: const Text('Try again'),
            ),
          ),
        ] else if (choices != null) ...<Widget>[
          PhotosBackupNetworkChoice(
            value: choices.cellular,
            onChanged: _saving
                ? null
                : (value) => _changeRules((c) => c.copyWith(cellular: value)),
          ),
          StubeSettingsGroup(
            title: 'When to back up',
            children: <Widget>[
              StubeSwitchTile(
                title: 'Only while charging',
                value: choices.onlyWhileCharging,
                onChanged: _saving
                    ? null
                    : (on) => _changeRules(
                        (c) => c.copyWith(onlyWhileCharging: on),
                      ),
              ),
              StubeSwitchTile(
                title: 'Include videos',
                subtitle: 'Videos already backed up stay on your server.',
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
            title: defaultTargetPlatform == TargetPlatform.iOS
                ? 'Albums on this iPhone'
                : 'Folders on this phone',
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
          if (_noAlbum(choices))
            const StubeMessageBlock.info(
              message:
                  'Pick at least one album. Until then, backup stays as it '
                  'was.',
            ),
          if (choices.phoneAlbumsOn)
            if (_shared case final shared?) SharedPhoneAlbumsNotice(shared),
          Semantics(
            liveRegion: true,
            child: _failed
                ? const StubeMessageBlock.error(
                    message: 'That could not be saved. Try again.',
                  )
                : _said == null
                ? const SizedBox.shrink()
                : StubeMessageBlock.info(message: _said!),
          ),
        ],
      ],
    );
  }
}
