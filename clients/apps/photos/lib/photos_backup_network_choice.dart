import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/backup_policy.dart';
import 'texts/backup_rules_words.dart';
import 'texts/backup_rules_words_en.dart';

/// The mobile data a backup may use (mobile-apps D7).
class PhotosBackupNetworkChoice extends StatelessWidget {
  /// The choice; [onChanged] is null while nothing may be changed.
  const PhotosBackupNetworkChoice({
    required this.value,
    required this.onChanged,
    this.words = const EnglishBackupRulesWords(),
    super.key,
  });

  /// The words, in the screen's language.
  final BackupRulesWords words;

  /// What is chosen.
  final CellularUse value;

  /// The person chose.
  final ValueChanged<CellularUse>? onChanged;

  @override
  Widget build(BuildContext context) => RadioGroup<CellularUse>(
    groupValue: value,
    onChanged: (picked) {
      if (picked != null) onChanged?.call(picked);
    },
    child: StubeSettingsGroup(
      title: words.network,
      children: <Widget>[
        for (final choice in CellularUse.values)
          RadioListTile<CellularUse>(
            value: choice,
            enabled: onChanged != null,
            title: Text(words.cellular(choice)),
          ),
      ],
    ),
  );
}
