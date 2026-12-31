import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/stuck_notice.dart';
import 'texts/backup_rules_words.dart';
import 'texts/photos_texts.dart';

/// What the notice says in the language of [words].
StuckNoticeWords stuckNoticeWords(BackupRulesWords words) => StuckNoticeWords(
  channel: words.stuckChannel,
  title: words.stuckTitle,
  body: words.stuckBody,
);

/// The switch "Tell me when backup is stuck" (mobile-apps A42), on the Backup screen. It is on
/// only while the person turned it on and the phone shows this app's notifications; turning it on
/// is the only thing here that asks for that permission.
class StuckNoticeTile extends StatefulWidget {
  /// A switch for [notice].
  const StuckNoticeTile({required this.notice, this.onTurnedOn, super.key});

  /// The account's notice.
  final StuckNotice notice;

  /// Looks whether something already waits.
  final VoidCallback? onTurnedOn;

  @override
  State<StuckNoticeTile> createState() => _StuckNoticeTileState();
}

class _StuckNoticeTileState extends State<StuckNoticeTile>
    with WidgetsBindingObserver {
  bool? _chosen;
  var _allowed = false;
  var _refused = false;
  var _saving = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    unawaited(_read());
  }

  // The person may be back from the phone's settings.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(_read());
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  Future<void> _read() async {
    final chosen = await widget.notice.isOn();
    final allowed = await widget.notice.phone.allowed();
    if (!mounted || _saving) return;
    setState(() {
      _chosen = chosen;
      _allowed = allowed;
      if (allowed) _refused = false;
    });
  }

  Future<void> _change(bool on) async {
    setState(() => _saving = true);
    var refused = false;
    try {
      if (on) {
        refused = !await widget.notice.turnOn();
      } else {
        await widget.notice.turnOff();
      }
    } on Object {
      // The switch shows what was saved.
    }
    _saving = false;
    if (!mounted) return;
    setState(() => _refused = refused);
    await _read();
    if (on && !refused) widget.onTurnedOn?.call();
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final words = PhotosTexts.of(context).backupWords.rules;
    final chosen = _chosen ?? false;
    final blocked = _refused || chosen && !_allowed;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        StubeSwitchTile(
          key: const ValueKey('photos-backup-stuck-notice'),
          flush: true,
          title: words.stuckSwitch,
          subtitle: words.stuckSwitchNote,
          value: chosen && _allowed,
          onChanged: _chosen == null || _saving ? null : _change,
        ),
        if (blocked) ...<Widget>[
          Padding(
            padding: EdgeInsets.symmetric(horizontal: tokens.space4),
            child: StubeMessageBlock.info(message: words.stuckNotAllowed),
          ),
          TextButton(
            key: const ValueKey('photos-backup-stuck-notice-settings'),
            onPressed: () => unawaited(widget.notice.phone.openSettings()),
            child: Text(words.openNotificationSettings),
          ),
        ],
      ],
    );
  }
}
