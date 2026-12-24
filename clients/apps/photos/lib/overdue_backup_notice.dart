import 'dart:async';

import 'package:flutter/foundation.dart' show defaultTargetPlatform;
import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/overdue_backup.dart';
import 'photos_backup_status.dart';
import 'photos_backup_status_screen.dart' show photosBackupDay;

/// Says that automatic backup has not succeeded for a day, and takes no space when it has or is
/// off. It asks [read] when it appears, when its page is in front again, when the app comes back,
/// after each of [changes] and when [choice] is flipped.
class OverdueBackupNotice extends StatefulWidget {
  /// Creates the notice. With [onOpen] it offers a way to the Backup screen.
  const OverdueBackupNotice({
    required this.read,
    this.onOpen,
    this.changes,
    this.choice,
    super.key,
  });

  /// Whether automatic backup is overdue now.
  final Future<OverdueBackup?> Function() read;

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
  OverdueBackup? _overdue;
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
    final overdue = await widget.read();
    if (!mounted || read != _reads) return;
    setState(() => _overdue = overdue);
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
    final overdue = _overdue;
    if (overdue == null) return const SizedBox.shrink();
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final open = widget.onOpen;
    final message = Semantics(
      container: true,
      liveRegion: true,
      child: StubeMessageBlock.error(message: _words(overdue)),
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
