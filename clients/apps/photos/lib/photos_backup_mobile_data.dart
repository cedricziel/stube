import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart' show showStubeDialog;

import 'texts/backup_words.dart';

/// Asks before photos may go over mobile data, saying how many wait first. True only when the
/// person allowed it.
Future<bool> askForMobileData(
  BuildContext context, {
  required BackupWords words,
  required int items,
  required int? photos,
}) async =>
    await showStubeDialog<bool>(
      context: context,
      builder: (dialog) => AlertDialog(
        scrollable: true,
        content: Text(
          words.headline.mobileDataQuestion(
            items: items,
            photos: photos,
            setting: words.rules.network,
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.pop(dialog, false),
            child: Text(words.rules.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(dialog, true),
            child: Text(words.headline.allowMobileData),
          ),
        ],
      ),
    ) ??
    false;
