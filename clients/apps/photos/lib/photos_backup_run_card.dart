import 'dart:async';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/item_picture.dart';
import 'photos_backup_status.dart';
import 'texts/backup_list_words.dart';
import 'texts/photos_texts.dart';

/// How far the run in progress is: a ring, how many of its items are saved, over what and
/// since when. The ring turns without figures while the total is not known.
class BackupRunHeader extends StatelessWidget {
  /// The head of the running card.
  const BackupRunHeader({required this.progress, this.network, super.key});

  /// The run.
  final PhotosBackupProgress progress;

  /// "On Wi-Fi" or "On mobile data"; null when not known.
  final String? network;

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme;
    final scheme = Theme.of(context).colorScheme;
    final says = PhotosTexts.of(context).backupWords;
    final words = says.headline;
    final total = progress.totalItems;
    final done = total == null || total == 0
        ? null
        : progress.doneItems / total;
    // Rounded down: never 100% while something is left.
    final percent = done == null ? null : '${(done * 100).floor()}%';
    final since = switch (progress.startedAt) {
      final at? => words.startedAt(
        MaterialLocalizations.of(context)
            .formatTimeOfDay(TimeOfDay.fromDateTime(at)),
      ),
      null => null,
    };
    final how = [?network, ?since].join(' · ');
    final ring = SizedBox.square(
      dimension: tokens.space16 + tokens.space4,
      child: Stack(
        fit: StackFit.expand,
        children: <Widget>[
          Semantics(
            container: true,
            child: CircularProgressIndicator(
              value: done,
              strokeWidth: tokens.space2,
              strokeAlign: CircularProgressIndicator.strokeAlignInside,
              backgroundColor: scheme.outlineVariant,
              // The value must read as a number; what is left goes with the name.
              semanticsLabel: says.lists.progress(
                progress.leftItems == null
                    ? null
                    : backupRunRest(progress, says.lists),
              ),
              semanticsValue: percent,
            ),
          ),
          if (percent != null)
            Center(
              child: ExcludeSemantics(
                // The figure has to stay inside the ring; the words beside it grow.
                child: Text(
                  percent,
                  style: style.titleMedium,
                  textScaler: TextScaler.noScaling,
                ),
              ),
            ),
        ],
      ),
    );
    final beside = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: <Widget>[
        Text(
          total == null
              ? words.backingUp(null, progress.doneItems)
              : words.backingUpNow,
          style: style.titleMedium,
        ),
        if (total != null)
          Text(
            words.inThisBackup(progress.doneItems, total),
            style: style.bodyMedium,
          ),
        if (how.isNotEmpty)
          Text(
            how,
            style: style.bodyMedium?.copyWith(color: scheme.onSurfaceVariant),
          ),
      ],
    );
    if (stubeLargeText(context)) {
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Center(child: ring),
          SizedBox(height: tokens.space3),
          beside,
        ],
      );
    }
    return Row(
      children: <Widget>[
        ring,
        SizedBox(width: tokens.space4),
        Expanded(child: beside),
      ],
    );
  }
}

/// How many are left, or how many failed once none are.
String backupRunRest(PhotosBackupProgress progress, BackupListWords words) =>
    progress.leftItems == 0 && progress.failedItems > 0
    // Nothing left and the ring short of full: say where the rest went.
    ? words.failedCount(progress.failedItems)
    : words.left(progress.leftItems ?? 0);

/// The run's bytes, as far as they are known.
String? _runBytes(PhotosBackupProgress progress, BackupListWords words) =>
    switch (progress.totalBytes) {
      final all? => words.of(words.size(progress.doneBytes), words.size(all)),
      null when progress.doneBytes > 0 => words.soFar(
        words.size(progress.doneBytes),
      ),
      null => null,
    };

/// The item being sent with its size and its own bar, below a hairline, then the run's bytes
/// and how many are left. What is not known is left out.
class BackupRunItem extends StatefulWidget {
  /// The foot of the running card.
  const BackupRunItem({required this.progress, this.pictures, super.key});

  /// The run.
  final PhotosBackupProgress progress;

  /// Where the file's name comes from.
  final BackupItemPictures? pictures;

  @override
  State<BackupRunItem> createState() => _BackupRunItemState();
}

class _BackupRunItemState extends State<BackupRunItem> {
  String? _name;

  @override
  void initState() {
    super.initState();
    unawaited(_read());
  }

  @override
  void didUpdateWidget(BackupRunItem old) {
    super.didUpdateWidget(old);
    if (old.progress.currentId == widget.progress.currentId) return;
    _name = null;
    unawaited(_read());
  }

  Future<void> _read() async {
    final id = widget.progress.currentId;
    if (id == null) return;
    final name = await widget.pictures?.name(id);
    if (!mounted || name == null || id != widget.progress.currentId) return;
    setState(() => _name = name);
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    final style = Theme.of(context).textTheme;
    final words = PhotosTexts.of(context).backupWords.lists;
    final progress = widget.progress;
    final sent = progress.currentBytesSent;
    final size = progress.currentBytesTotal;
    final line = [
      ?(progress.currentName ?? _name),
      if (size != null) words.size(size),
    ].join(' · ');
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        const Divider(),
        if (line.isNotEmpty) ...<Widget>[
          Text(line, style: style.bodyMedium),
          SizedBox(height: tokens.space2),
        ],
        if (sent != null && size != null && size > 0) ...<Widget>[
          ExcludeSemantics(
            child: LinearProgressIndicator(
              value: (sent / size).clamp(0, 1),
              backgroundColor: Theme.of(context).colorScheme.outlineVariant,
            ),
          ),
          SizedBox(height: tokens.space2),
        ],
        Row(
          mainAxisAlignment: MainAxisAlignment.spaceBetween,
          children: <Widget>[
            Flexible(
              child: Text(
                _runBytes(progress, words) ?? '',
                style: style.bodySmall,
              ),
            ),
            if (progress.totalItems != null)
              Flexible(
                child: ExcludeSemantics(
                  child: Text(
                    backupRunRest(progress, words),
                    style: style.bodySmall,
                  ),
                ),
              ),
          ],
        ),
      ],
    );
  }
}
