import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/overdue_backup.dart';
import 'backup/restore_attention.dart';
import 'photos_backup_status.dart';
import 'photos_backup_status_screen.dart' show photosBackupDay;

/// Says that automatic backup has not succeeded for a day, what a restore of the server left to
/// know, or both, and takes no space when there is neither. It asks [read] and [restore] when it
/// appears, when its page is in front again, when the app comes back, after each of [changes] and
/// when [choice] is flipped.
class OverdueBackupNotice extends StatefulWidget {
  /// Creates the notice. With [onOpen] it offers a way to the Backup screen.
  const OverdueBackupNotice({
    required this.read,
    this.onOpen,
    this.changes,
    this.choice,
    this.restore,
    super.key,
  });

  /// Whether automatic backup is overdue now.
  final Future<OverdueBackup?> Function() read;

  /// What a restore of the server leaves to say; it is said before the overdue backup.
  final Future<RestoreAttention?> Function()? restore;

  /// Opens the Backup screen.
  final VoidCallback? onOpen;

  /// Something that may have changed the answer, such as a run that ended.
  final Stream<Object?>? changes;

  /// The choice to back up automatically; flipping it changes the answer too.
  final Listenable? choice;

  @override
  State<OverdueBackupNotice> createState() => _OverdueBackupNoticeState();
}

class _OverdueBackupNoticeState extends State<OverdueBackupNotice>
    with WidgetsBindingObserver {
  String? _message;
  StreamSubscription<Object?>? _changes;
  var _inFront = false;
  var _reads = 0;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _changes = widget.changes?.listen((_) => unawaited(_read()));
    widget.choice?.addListener(_read);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final inFront = ModalRoute.isCurrentOf(context) ?? true;
    if (inFront && !_inFront) unawaited(_read());
    _inFront = inFront;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    if (state == AppLifecycleState.resumed) unawaited(_read());
  }

  Future<void> _read() async {
    final read = ++_reads;
    final restore = await widget.restore?.call();
    final overdue = await widget.read();
    final said = [
      if (restore != null) _restoreWords(restore),
      if (overdue != null) _words(overdue),
    ];
    final message = said.isEmpty ? null : said.join(' ');
    if (!mounted || read != _reads) return;
    setState(() => _message = message);
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    unawaited(_changes?.cancel());
    widget.choice?.removeListener(_read);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final words = _message;
    if (words == null) return const SizedBox.shrink();
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final open = widget.onOpen;
    final message = Semantics(
      container: true,
      liveRegion: true,
      child: StubeMessageBlock.error(message: words),
    );
    if (open == null) {
      return Padding(
        padding: EdgeInsets.only(bottom: tokens.space3),
        child: message,
      );
    }
    return Material(
      color: Theme.of(context).colorScheme.surfaceContainerHigh,
      child: Padding(
        padding: EdgeInsets.fromLTRB(
          tokens.space4,
          tokens.space3,
          tokens.space4,
          tokens.space1,
        ),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            message,
            Align(
              alignment: AlignmentDirectional.centerStart,
              child: TextButton(
                key: const ValueKey('photos-overdue-open-backup'),
                onPressed: open,
                child: const Text('Open Backup'),
              ),
            ),
          ],
        ),
      ),
    );
  }

  static String _restoreWords(RestoreAttention restore) => [
    if (restore.gone == 1)
      '1 item is gone from the server since it was restored.',
    if (restore.gone > 1)
      '${restore.gone} items are gone from the server since it was restored.',
    if (restore.heldUp)
      'A shared album is holding up the check of your photos'
          // Already said by the count before it.
          '${restore.gone > 0 ? '' : ' after the server was restored'}.',
  ].join(' ');

  static String _words(OverdueBackup overdue) {
    final code = overdue.stopReason;
    final hold = code == null ? null : PhotosBackupHold.fromCode(code);
    final label = hold?.itemLabelOn(defaultTargetPlatform);
    final reason = label == null
        ? ''
        : ' Last try: $label${label.endsWith('.') ? '' : '.'}';
    return 'Automatic backup has not finished since '
        '${photosBackupDay(overdue.since)}.$reason';
  }
}
