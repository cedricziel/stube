import 'package:material_ui/material_ui.dart';
import 'package:stube_ui/stube_ui.dart';

import 'backup/backup_policy.dart';

/// The mobile data a backup may use (mobile-apps D7).
class PhotosBackupNetworkChoice extends StatelessWidget {
  /// The choice; [onChanged] is null while nothing may be changed.
  const PhotosBackupNetworkChoice({
    required this.value,
    required this.onChanged,
    super.key,
  });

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
      title: 'Network',
      children: <Widget>[
        for (final (choice, label) in const [
          (CellularUse.never, 'Wi-Fi only'),
          (CellularUse.photos, 'Wi-Fi and mobile data for photos'),
          (
            CellularUse.photosAndVideos,
            'Wi-Fi and mobile data for photos and videos',
          ),
        ])
          RadioListTile<CellularUse>(
            value: choice,
            enabled: onChanged != null,
            title: Text(label),
          ),
      ],
    ),
  );
}
