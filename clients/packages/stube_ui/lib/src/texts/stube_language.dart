import 'package:material_ui/material_ui.dart';

/// The languages Stube's own texts exist in (interface-language design D2).
enum StubeLanguage {
  /// English, also for everybody whose language Stube does not have.
  english(Locale('en')),

  /// German with "du".
  german(Locale('de')),

  /// German with "Sie". No device asks for it; a person chooses it.
  germanFormal(Locale('de'));

  const StubeLanguage(this.locale);

  /// What Material and the formats of dates use.
  final Locale locale;

  /// The first of the phone's languages that Stube has.
  static StubeLanguage ofDevice(List<Locale> preferred) {
    for (final Locale(:languageCode) in preferred) {
      if (languageCode == 'de') return german;
      if (languageCode == 'en') return english;
    }
    return english;
  }
}

/// The language of the translated screens below. An app puts it above its navigator, so that
/// dialogs and pushed pages find it; without one they are in English.
class StubeLanguageScope extends InheritedWidget {
  /// Shows the translated screens in [child] in [language].
  const StubeLanguageScope({
    required this.language,
    required super.child,
    super.key,
  });

  /// The language to show.
  final StubeLanguage language;

  /// The language around [context].
  static StubeLanguage of(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<StubeLanguageScope>()
          ?.language ??
      StubeLanguage.english;

  @override
  bool updateShouldNotify(StubeLanguageScope oldWidget) =>
      language != oldWidget.language;
}

/// Marks [child] as a screen whose every text is translated: Material's own texts, such as the
/// tooltip of a back button, follow the language too. Other screens keep them in English.
class StubeTranslated extends StatelessWidget {
  /// Creates the mark.
  const StubeTranslated({required this.child, super.key});

  /// The translated screen.
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final around = Localizations.localeOf(context);
    final locale = StubeLanguageScope.of(context).locale;
    return Localizations.override(
      context: context,
      // The same language keeps its region, which decides how dates look.
      locale: around.languageCode == locale.languageCode ? around : locale,
      delegates: GlobalMaterialLocalizations.delegates,
      child: child,
    );
  }
}
