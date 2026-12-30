import '../byte_size.dart';
import '../import/share_eligibility.dart' show Ineligible;
import 'share_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanShareWords extends ShareWords {
  /// Creates the words.
  const GermanShareWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  @override
  String get title => 'Zu Stube Photos hinzufügen';
  @override
  String get addTo => 'Hinzufügen zu';
  @override
  String get libraryOnly => 'Nur in die Mediathek';
  @override
  String get libraryOnlyNote => _say(
    'Kommt in deine Mediathek, in kein Album.',
    'Kommt in Ihre Mediathek, in kein Album.',
  );
  @override
  String where(String server, String? household) => household == null
      ? '$server · Aktueller Haushalt'
      : '$server · Haushalt $household';
  @override
  String get signInFirst => _say(
    'Melde dich zuerst bei Stube Photos an.',
    'Melden Sie sich zuerst bei Stube Photos an.',
  );
  @override
  String get chooseAccount => _say(
    'Wähle das Konto, zu dem sie hinzugefügt werden.',
    'Wählen Sie das Konto, zu dem sie hinzugefügt werden.',
  );
  @override
  String get sharedWithYou => _say('Mit dir geteilt', 'Mit Ihnen geteilt');
  @override
  String get unnamedAlbum => 'Album';
  @override
  String get understood => 'Verstanden';
  @override
  String get readingAlbums =>
      _say('Deine Alben werden gelesen', 'Ihre Alben werden gelesen');
  @override
  String get albumsUnavailable =>
      'Die Alben können gerade nicht angezeigt werden.';
  @override
  String get albumsDenied =>
      'Für dieses Konto können keine Alben angezeigt werden.';
  @override
  String get audienceUnknown =>
      'Stube Photos kann nicht prüfen, wer dieses Album sehen kann. Fotos, die '
      '${_say('du hinzufügst', 'Sie hinzufügen')}, kommen hinein, mit ihrem '
      'Standort, für alle, die es sehen können.';
  String get _more =>
      ' Wem es gehört, kann es später mit mehr Personen teilen.';
  String get _join =>
      'Fotos, die ${_say('du hinzufügst', 'Sie hinzufügen')}, kommen hinein, '
      'mit ihrem Standort, für alle, die es sehen können.';
  @override
  String audienceShared({required bool theirs}) =>
      'Dieses Album ist geteilt. $_join${theirs ? _more : ''}';
  @override
  String audienceNamed(String names, {required bool theirs}) =>
      'Dieses Album ist mit $names geteilt. $_join${theirs ? _more : ''}';
  @override
  String get mobileData => 'Dieses Mal über mobile Daten hochladen';
  @override
  String get mobileDataNote =>
      'Sonst wartet das Hochladen auf ein erlaubtes Netz.';
  @override
  String get preparing => 'Wird vorbereitet';
  @override
  String size(int bytes) => byteSize(bytes, comma: true);
  @override
  String summary(int count, String size) =>
      '${count == 1 ? '1 Objekt' : '$count Objekte'}, $size';
  @override
  String get add => 'Hinzufügen';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get close => 'Schließen';
  @override
  String get adding => 'Wird hinzugefügt';
  @override
  String andMore(String shown, int more) => '$shown und $more weitere';
  @override
  String notMedia(int count, String names) => count == 1
      ? '1 Objekt ist kein Foto oder Video und wurde ausgelassen: $names'
      : '$count Objekte sind keine Fotos oder Videos und wurden ausgelassen: $names';
  @override
  String unidentified(int count, String names) => count == 1
      ? '1 Objekt konnte nicht erkannt werden und wurde ausgelassen: $names'
      : '$count Objekte konnten nicht erkannt werden und wurden ausgelassen: $names';
  @override
  String unreadable(int count, String names) => count == 1
      ? '1 Objekt konnte nicht gelesen werden und wurde ausgelassen: $names'
      : '$count Objekte konnten nicht gelesen werden und wurden ausgelassen: $names';
  @override
  String tooSlow(int count, String names) => count == 1
      ? '1 Objekt ließ sich nicht rechtzeitig öffnen und wurde ausgelassen: $names'
      : '$count Objekte ließen sich nicht rechtzeitig öffnen und wurden ausgelassen: $names';
  @override
  String overSize(int count, String names) => count == 1
      ? '1 Objekt ist zu groß, um es auf einmal zu teilen, und wurde ausgelassen: $names'
      : '$count Objekte sind zu groß, um sie auf einmal zu teilen, und wurden ausgelassen: $names';
  @override
  String overCap(int count) => count == 1
      ? '1 weiteres Objekt wurde ausgelassen, weil es für ein Mal zu viele sind.'
      : '$count weitere Objekte wurden ausgelassen, weil es für ein Mal zu viele sind.';
  @override
  String noSpace(int count, String names, String device) {
    final dem = device.startsWith('i') ? device : 'Gerät';
    return count == 1
        ? 'Nicht genug Speicher auf diesem $dem für 1 Objekt: $names'
        : 'Nicht genug Speicher auf diesem $dem für $count Objekte: $names';
  }

  @override
  String get preparingTitle => 'Das Geteilte wird vorbereitet…';
  @override
  String get readingItems => 'Das Geteilte wird gelesen';
  @override
  String checked(int ready, int total) => '$ready von $total Objekten geprüft';
  @override
  String refusal(Ineligible reason) => switch (reason) {
    Ineligible.choiceInvalid => _say(
      'Diese Wahl geht nicht. Prüfe sie und versuche es noch einmal.',
      'Diese Wahl geht nicht. Prüfen Sie sie und versuchen Sie es noch einmal.',
    ),
    Ineligible.choiceStale => _say(
      'Das wurde für ein anderes Konto vorbereitet. Wähle dieses Konto, um es hinzuzufügen.',
      'Das wurde für ein anderes Konto vorbereitet. Wählen Sie dieses Konto, um es hinzuzufügen.',
    ),
    Ineligible.unavailable => _say(
      'Das ließ sich gerade nicht hinzufügen. Versuche es noch einmal.',
      'Das ließ sich gerade nicht hinzufügen. Versuchen Sie es noch einmal.',
    ),
    Ineligible.alreadyDecided => 'Das wurde schon hinzugefügt.',
    Ineligible.signedOut ||
    Ineligible.householdChanged ||
    Ineligible.generationChanged ||
    Ineligible.noAccount ||
    Ineligible.noHousehold =>
      'Dieses Konto ist hier nicht mehr angemeldet. Nichts wurde hinzugefügt.',
    _ => 'Das kann nicht mehr hinzugefügt werden.',
  };
  @override
  String get removeFailed => _say(
    'Die Kopien ließen sich gerade nicht entfernen. Versuche es noch einmal.',
    'Die Kopien ließen sich gerade nicht entfernen. Versuchen Sie es noch einmal.',
  );
}
