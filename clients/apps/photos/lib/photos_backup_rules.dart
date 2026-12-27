import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'photos_backup_automatic_tile.dart';
import 'photos_backup_network_choice.dart';
import 'photos_backup_settings_page.dart';

/// Where a set-up backup saves to and when it runs, on the Backup screen. Each change is saved
/// as it is made.
class PhotosBackupRules extends StatefulWidget {
  /// Creates the rules over [settings].
  const PhotosBackupRules({
    required this.settings,
    this.folder,
    this.onChanged,
    super.key,
  });

  /// What is read and saved.
  final PhotosBackupSettings settings;

  /// The name of this phone's folder as it was set up, or null when it is not known.
  final String? folder;

  /// A change was saved.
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

  @override
  void initState() {
    super.initState();
    unawaited(_read());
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
    });
  }

  Future<void> _change(
    PhotosBackupChoices Function(PhotosBackupChoices choices) change,
  ) async {
    final before = _choices!;
    setState(() {
      _choices = change(before);
      _saving = true;
      _said = null;
      _failed = false;
    });
    try {
      // Over what is saved now, so nothing changed elsewhere is written back.
      final next = change(await widget.settings.read());
      final settled = await widget.settings.save(next);
      if (!mounted) return;
      setState(() {
        _choices = next;
        _saving = false;
        _said = settled
            ? widget.settings.scheduleFailure?.call()?.message
            : 'An upload that was already under way may still finish.';
      });
      widget.onChanged?.call();
    } on Object {
      if (!mounted) return;
      setState(() {
        _choices = before;
        _saving = false;
        _failed = true;
      });
    }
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
                : (value) => _change((c) => c.copyWith(cellular: value)),
          ),
          StubeSettingsGroup(
            title: 'When to back up',
            children: <Widget>[
              StubeSwitchTile(
                title: 'Only while charging',
                value: choices.onlyWhileCharging,
                onChanged: _saving
                    ? null
                    : (on) => _change((c) => c.copyWith(onlyWhileCharging: on)),
              ),
              StubeSwitchTile(
                title: 'Include videos',
                subtitle: 'Videos already backed up stay on your server.',
                value: choices.includeVideos,
                onChanged: _saving
                    ? null
                    : (on) => _change((c) => c.copyWith(includeVideos: on)),
              ),
            ],
          ),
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
