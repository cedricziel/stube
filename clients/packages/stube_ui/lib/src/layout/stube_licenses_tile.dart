import 'package:material_ui/material_ui.dart';

import 'stube_settings_tiles.dart';

/// The settings row that opens the licences of what [appName] is built with.
class StubeLicensesTile extends StatelessWidget {
  /// Creates the row.
  const StubeLicensesTile({required this.appName, super.key});

  /// The app's name, shown above the licences.
  final String appName;

  @override
  Widget build(BuildContext context) => StubeValueTile(
    title: 'Licences',
    value: 'Open source software and fonts',
    icon: 'info',
    onTap: () => showLicensePage(context: context, applicationName: appName),
  );
}
