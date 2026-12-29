import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup_pill.dart' show WaitingToBackUp;
import 'import/import_queue.dart';
import 'import/import_queue_file.dart' show OpenImportQueue;
import 'import/inbox_takeover.dart' show ShareInboxOf;
import 'texts/photos_texts.dart';

/// The states an imported item no longer leaves on its own.
const _settled = {'done', 'skipped', 'failed', 'cancelled'};

/// Whether anything shared to the account is still being added: an unsettled item in its queue
/// [file], or a share the iPhone extension holds for it. Null when it cannot be told.
Future<bool?> readSharedStillAdding({
  required File file,
  required AccountScope scope,
  required OpenImportQueue open,
  ShareInboxOf? inbox,
}) async {
  try {
    final held = (await inbox?.call())?.accountDirectory(scope);
    if (held != null && held.existsSync() && held.listSync().isNotEmpty) {
      return true;
    }
    final queue = await open(file, scope);
    // No queue file is no share; a file that cannot be opened as a queue cannot be told.
    if (queue == null) return file.existsSync() ? null : false;
    try {
      for (final batch in await queue.batches()) {
        if (batch.state == 'cancelled') continue;
        final items = await queue.items(batch.id);
        if (items.any((item) => !_settled.contains(item.state))) return true;
      }
      return false;
    } finally {
      await queue.close();
    }
  } on Object {
    return null;
  }
}

/// What a sign-out does, in at most three short paragraphs. Until the reads answer, and when
/// they cannot, it says only what is true either way.
class PhotosSignOutWords extends StatelessWidget {
  /// Creates the words.
  const PhotosSignOutWords({
    required this.waiting,
    required this.sharing,
    super.key,
  });

  /// How many items wait to be backed up.
  final Future<WaitingToBackUp?>? waiting;

  /// Whether shared items are still being added.
  final Future<bool?>? sharing;

  // Null is a read that has not answered or cannot: nothing is claimed about a count.
  static String? _backup(PhotosTexts says, WaitingToBackUp? waiting) {
    if (waiting == null) return says.signOutStopsBackup;
    if (!waiting.setUp) return null;
    return switch (waiting.items) {
      null || 0 => says.signOutStopsBackup,
      final count => says.signOutWaiting(count),
    };
  }

  @override
  Widget build(BuildContext context) {
    final tokens = Theme.of(context).extension<StubeTokens>()!;
    return FutureBuilder<WaitingToBackUp?>(
      future: waiting,
      builder: (context, count) => FutureBuilder<bool?>(
        future: sharing,
        builder: (context, adding) {
          final says = PhotosTexts.of(context);
          final paragraphs = <String>[
            ?_backup(says, count.data),
            says.signOutKeeps,
            if (adding.data != false) says.signOutStopsShares,
          ];
          return Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              for (final (index, words) in paragraphs.indexed) ...<Widget>[
                if (index > 0) SizedBox(height: tokens.space3),
                Text(words),
              ],
            ],
          );
        },
      ),
    );
  }
}
