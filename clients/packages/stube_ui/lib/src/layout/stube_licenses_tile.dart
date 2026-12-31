import 'package:material_ui/material_ui.dart';

import '../texts/stube_language.dart';
import '../texts/stube_texts.dart';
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

  /// A leading icon name from the shared set, or null where the rows around it have none.
  final String? icon;

  @override
  Widget build(BuildContext context) {
    final says = StubeTexts.ofScreen(context);
    final translated =
        StubeTranslated.languageOf(context) != StubeLanguage.english;
    return StubeValueTile(
      title: says.licenses,
      value: says.licensesMeaning,
      icon: icon,
      onTap: () => Navigator.of(context).push(
        MaterialPageRoute<void>(
          builder: (_) {
            // The page draws on the colour of cards, unlike every other page.
            final theme = Theme.of(context);
            final page = Theme(
              data: theme.copyWith(cardColor: theme.scaffoldBackgroundColor),
              child: LicensePage(applicationName: appName),
            );
            return translated ? StubeTranslated(child: page) : page;
          },
        ),
      ),
    );
  }
}
