import 'package:material_ui/material_ui.dart';

import 'stube_settings_tiles.dart';

/// The settings row that opens the licences of what [appName] is built with.
class StubeLicensesTile extends StatelessWidget {
  /// Creates the row.
  const StubeLicensesTile({
    required this.appName,
    this.icon = 'info',
    super.key,
  });

  /// The app's name, shown above the licences.
  final String appName;

  /// The leading icon's name; null beside rows that have none.
  final String? icon;

  @override
  Widget build(BuildContext context) => StubeValueTile(
    title: 'Licences',
    value: 'Open source software and fonts',
    icon: icon,
    onTap: () => showLicensePage(context: context, applicationName: appName),
  );
}
