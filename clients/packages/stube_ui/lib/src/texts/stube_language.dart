import 'dart:async';

import 'package:material_ui/material_ui.dart';

import 'german_material.dart';

/// The languages Stube's own texts exist in (interface-language design D2).
enum StubeLanguage {
  /// English, also for everybody whose language Stube does not have.
  english(Locale('en'), 'en'),

  /// German with "du".
  german(Locale('de'), 'de'),

  /// German with "Sie". No device asks for it; a person chooses it.
  germanFormal(Locale('de'), 'de-x-formal');

  const StubeLanguage(this.locale, this.tag);

  /// What Material and the formats of dates use.
  final Locale locale;

  /// How the account keeps it.
  final String tag;

  /// The language a person chose for their account, or null for the one of each device.
  static StubeLanguage? ofTag(String? tag) {
    for (final language in values) {
      if (language.tag == tag) return language;
    }
    return null;
  }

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
    StubeLanguage? device,
    this.chosen,
    super.key,
  }) : device = device ?? language;

  /// The language to show.
  final StubeLanguage language;

  /// The phone's own language: the one of every page while nobody is signed in.
  final StubeLanguage device;

  /// What the person chose for their account, or null for the language of each device.
  final StubeLanguage? chosen;

  /// What the person around [context] chose for their account.
  static StubeLanguage? chosenOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<StubeLanguageScope>()?.chosen;

  /// The phone's own language, for a text that is shown once the person is signed out.
  static StubeLanguage deviceOf(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<StubeLanguageScope>()
          ?.device ??
      StubeLanguage.english;

  /// The language around [context].
  static StubeLanguage of(BuildContext context) =>
      context
          .dependOnInheritedWidgetOfExactType<StubeLanguageScope>()
          ?.language ??
      StubeLanguage.english;

  /// The language around [context] as a BCP 47 tag, for a module that picks its texts and formats
  /// by it. It keeps the phone's region where the language is the same, such as `de-AT`. A phone
  /// without any of Stube's languages gives its own, so that dates keep its formats.
  static String tagOf(BuildContext context) {
    final language = of(context);
    if (language == StubeLanguage.germanFormal) return language.tag;
    final phone = View.of(context).platformDispatcher.locales;
    for (final locale in phone) {
      if (locale.languageCode == language.locale.languageCode) {
        return locale.toLanguageTag();
      }
    }
    return chosenOf(context) == null && phone.isNotEmpty
        ? phone.first.toLanguageTag()
        : language.tag;
  }

  @override
  bool updateShouldNotify(StubeLanguageScope oldWidget) =>
      language != oldWidget.language ||
      device != oldWidget.device ||
      chosen != oldWidget.chosen;
}

/// Marks [child] as a screen whose every text is translated: Material's own texts, such as the
/// tooltip of a back button, follow the language too. Other screens keep them in English.
class StubeTranslated extends StatelessWidget {
  /// Creates the mark.
  const StubeTranslated({required this.child, super.key});

  /// The translated screen.
  final Widget child;

  /// The language of the screen around [context]: English unless the screen is translated. For a
  /// part that both kinds of screens share.
  static StubeLanguage languageOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Translated>()?.translated ??
          false
      ? StubeLanguageScope.of(context)
      : StubeLanguage.english;

  /// Material's own texts in the language around [context], for a sheet or dialog that needs one
  /// before it is built, such as the name of its barrier.
  static MaterialLocalizations materialOf(BuildContext context) {
    final locale = StubeLanguageScope.of(context).locale;
    var texts = MaterialLocalizations.of(context);
    if (Localizations.localeOf(context).languageCode != locale.languageCode) {
      // Flutter has its texts in memory, so this answers at once.
      unawaited(
        stubeMaterialDelegate.load(locale).then((loaded) => texts = loaded),
      );
    }
    return texts;
  }

  @override
  Widget build(BuildContext context) {
    final locale = StubeLanguageScope.of(context).locale;
    return _inLanguage(context, locale, translated: true, child: child);
  }
}

/// Marks [child] as a screen that is still in English inside a translated one, such as a page
/// above a translated navigation bar.
class StubeUntranslated extends StatelessWidget {
  /// Creates the mark.
  const StubeUntranslated({required this.child, super.key});

  /// The English screen.
  final Widget child;

  @override
  Widget build(BuildContext context) => _inLanguage(
    context,
    StubeLanguage.english.locale,
    translated: false,
    child: child,
  );
}

Widget _inLanguage(
  BuildContext context,
  Locale locale, {
  required bool translated,
  required Widget child,
}) {
  final around = Localizations.localeOf(context);
  return Localizations.override(
    context: context,
    // The same language keeps its region, which decides how dates look.
    locale: around.languageCode == locale.languageCode ? around : locale,
    delegates: const [
      stubeMaterialDelegate,
      ...GlobalMaterialLocalizations.delegates,
    ],
    child: _Translated(translated: translated, child: child),
  );
}

class _Translated extends InheritedWidget {
  const _Translated({required this.translated, required super.child});

  final bool translated;

  @override
  bool updateShouldNotify(_Translated oldWidget) =>
      translated != oldWidget.translated;
}
