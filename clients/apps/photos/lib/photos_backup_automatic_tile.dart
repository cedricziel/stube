import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/automatic_backup.dart';

/// What to do about the phone's background schedule after saving a choice.
extension ScheduleFailureMessage on ScheduleFailure {
  /// Shown on both Backup and Backup settings.
  String get message => switch (this) {
    ScheduleFailure.schedule =>
      'Your phone could not schedule automatic backup. Use “Back up now”. '
          'Photos will try scheduling again next time it starts.',
    ScheduleFailure.cancel => 'Your phone could not cancel scheduled work. Photos will try again next time it starts.',
  };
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
    super.key,
  });

  /// Saves the choice and applies it.
  final AutomaticBackupControl control;

  /// How the words name the phone.
  final String phone;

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
    final failure = _saving || on == null
        ? null
        : widget.control.scheduleFailure.value;
    final uploads = applied == null || applied.uploadsSettled
        ? null
        : applied.failed
        ? 'Saved, but the ${widget.phone} could not be reached just now. '
              'It is applied the next time Photos starts.'
        : applied.stillRunning == 1
        ? 'Still stopping: one upload the ${widget.phone} started has not '
              'ended yet.'
        : 'Still stopping: ${applied.stillRunning} uploads the '
              '${widget.phone} started have not ended yet.';
    final note = _notSaved
        ? "Couldn't save this. Try again."
        : failure == null
        ? uploads
        : [failure.message, ?uploads].join(' ');
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        StubeSwitchTile(
          key: const ValueKey('photos-backup-automatic'),
          flush: true,
          title: 'Keep backing up automatically',
          subtitle: failure != null
              ? null
              : 'Your ${widget.phone} decides when; it can take hours. '
                    'Photos need not be open.',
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
                : StubeMessageBlock.info(
                    key: const ValueKey('photos-backup-automatic-note'),
                    message: note,
                  ),
          ),
      ],
    );
  }
}
