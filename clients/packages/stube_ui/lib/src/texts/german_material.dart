import 'package:intl/intl.dart' as intl;
import 'package:material_ui/material_ui.dart';

/// Material's own texts for Stube's screens. The German ones that only a screen reader says are
/// replaced where they are unusual, such as "Gitter" for what lies behind a sheet.
const stubeMaterialDelegate = _Delegate();

class _Delegate extends LocalizationsDelegate<MaterialLocalizations> {
  const _Delegate();

  @override
  bool isSupported(Locale locale) =>
      GlobalMaterialLocalizations.delegate.isSupported(locale);

  // Flutter's own answers at once, so this does too.
  @override
  Future<MaterialLocalizations> load(Locale locale) =>
      GlobalMaterialLocalizations.delegate
          .load(locale)
          .then(
            (loaded) => locale.languageCode == 'de' ? _German(locale) : loaded,
          );

  @override
  bool shouldReload(_Delegate old) => false;
}

class _German extends MaterialLocalizationDe {
  /// Flutter's formats for [locale], or for German where it has none for the region.
  factory _German(Locale locale) {
    final name = intl.Intl.canonicalizedLocale(locale.toString());
    return _German._(
      name,
      intl.DateFormat.localeExists(name) ? name : 'de',
      intl.NumberFormat.localeExists(name) ? name : 'de',
    );
  }

  _German._(String name, String dates, String numbers)
    : super(
        localeName: name,
        fullYearFormat: intl.DateFormat.y(dates),
        compactDateFormat: intl.DateFormat.yMd(dates),
        shortDateFormat: intl.DateFormat.yMMMd(dates),
        mediumDateFormat: intl.DateFormat.MMMEd(dates),
        longDateFormat: intl.DateFormat.yMMMMEEEEd(dates),
        yearMonthFormat: intl.DateFormat.yMMMM(dates),
        shortMonthDayFormat: intl.DateFormat.MMMd(dates),
        decimalFormat: intl.NumberFormat.decimalPattern(numbers),
        twoDigitZeroPaddedFormat: intl.NumberFormat('00', numbers),
      );

  @override
  String get alertDialogLabel => 'Hinweis';

  @override
  String get popupMenuLabel => 'Menü';

  @override
  String get scrimLabel => modalBarrierDismissLabel;
}
