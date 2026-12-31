import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/automatic_backup.dart';
import 'device_word.dart';
import 'texts/photos_texts.dart';

/// What is said when the phone did not take a change to its background schedule, with the way
/// to the setting where the person can change that.
class ScheduleNote extends StatelessWidget {
  /// Shows [message]; for [failure] that the person can lift, [openSettings] is offered.
  const ScheduleNote({
    required this.message,
    required this.failure,
    this.openSettings,
    super.key,
  });

  /// The words.
  final String message;

  /// What the phone refused, or null where the message is about something else.
  final ScheduleFailure? failure;

  /// Opens the app's page in the phone's settings.
  final Future<void> Function()? openSettings;

  @override
  Widget build(BuildContext context) {
    final block = StubeMessageBlock.info(message: message);
    final open = openSettings;
    if (failure != ScheduleFailure.refreshDenied || open == null) return block;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        block,
        TextButton(
          style: TextButton.styleFrom(padding: EdgeInsets.zero),
          // Where they do not open, the words above still say what is off.
          onPressed: () => unawaited(open().catchError((Object _) {})),
          child: Text(PhotosTexts.of(context).backupWords.page.settingsButton),
        ),
      ],
    );
  }
}

/// The switch "Keep backing up automatically" (mobile-apps 16.4, amendment A34), on the Backup
/// screen. The choice lives in [AutomaticBackupControl]; this only shows it and saves it, and says
/// in words when the system has not caught up: an upload that does not stop at once, or a system
/// that could not be reached (the choice is saved either way and applied at the next start).
///
/// The switch applies as soon as it is flipped, like every other settings switch. [phone] is how
/// the phone is named in the words: "iPhone" or "phone".
class AutomaticBackupSwitchTile extends StatefulWidget {
  /// A switch for [control].
  const AutomaticBackupSwitchTile({
    required this.control,
    this.phone = 'phone',
    this.openSettings,
    super.key,
  });

  /// Saves the choice and applies it.
  final AutomaticBackupControl control;

  /// How the words name the phone.
  final String phone;

  /// Opens the app's page in the phone's settings.
  final Future<void> Function()? openSettings;

  @override
  State<AutomaticBackupSwitchTile> createState() =>
      _AutomaticBackupSwitchTileState();
}

class _AutomaticBackupSwitchTileState extends State<AutomaticBackupSwitchTile> {
  bool? _on;
  var _saving = false;
  SettingApplied? _applied;
  var _notSaved = false;
  var _read = 0;

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void didUpdateWidget(AutomaticBackupSwitchTile old) {
    super.didUpdateWidget(old);
    if (!identical(old.control, widget.control)) {
      _on = null;
      // A save the old control still runs is not this one's: its answer is dropped.
      _saving = false;
      _applied = null;
      _notSaved = false;
      unawaited(_load());
    }
  }

  Future<void> _load() async {
    final read = ++_read;
    final on = await widget.control.switchFile.isOn();
    if (!mounted || read != _read) return;
    setState(() => _on = on);
  }

  Future<void> _change(bool on) async {
    final control = widget.control;
    final read = ++_read;
    setState(() {
      _saving = true;
      _on = on;
      _applied = null;
      _notSaved = false;
    });
    SettingApplied applied;
    try {
      applied = await control.setAutomatic(on: on);
    } on Object {
      // The choice could not even be saved: the switch goes back to what is on disk.
      if (!mounted || read != _read) return;
      final saved = await control.switchFile.isOn();
      if (!mounted || read != _read) return;
      setState(() {
        _on = saved;
        _saving = false;
        _notSaved = true;
      });
      return;
    }
    if (!mounted || read != _read) return;
    setState(() {
      _saving = false;
      _applied = applied;
    });
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final on = _on;
    final applied = _applied;
    final words = PhotosTexts.of(context).backupWords.rules;
    final failure = _saving || on == null
        ? null
        : widget.control.scheduleFailure.value;
    final uploads = applied == null || applied.uploadsSettled
        ? null
        : applied.failed
        ? words.savedForNextStart
        : words.stillStopping(applied.stillRunning);
    final note = _notSaved
        ? words.switchNotSaved
        : failure == null
        ? uploads
        : [words.scheduleFailed(failure, deviceWord()), ?uploads].join(' ');
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        StubeSwitchTile(
          key: const ValueKey('photos-backup-automatic'),
          flush: true,
          title: words.keepAutomatically,
          subtitle: failure != null ? null : words.deviceDecides(widget.phone),
          value: on ?? false,
          onChanged: on == null || _saving ? null : _change,
        ),
        if (note != null)
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: _notSaved
                ? StubeMessageBlock.error(
                    key: const ValueKey('photos-backup-automatic-note'),
                    message: note,
                  )
                : ScheduleNote(
                    key: const ValueKey('photos-backup-automatic-note'),
                    message: note,
                    failure: failure,
                    openSettings: widget.openSettings,
                  ),
          ),
      ],
    );
  }
}
