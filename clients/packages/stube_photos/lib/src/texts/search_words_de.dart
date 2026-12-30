import 'search_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanSearchWords extends SearchWords {
  /// Creates the words.
  const GermanSearchWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  @override
  String get title => 'Suche';
  @override
  String get field => 'Fotos suchen';
  @override
  String get start =>
      _say('Durchsuche deine Fotos', 'Durchsuchen Sie Ihre Fotos');
  @override
  String get startMeaning => _say(
    'Gib ein Wort ein, um zu suchen.',
    'Geben Sie ein Wort ein, um zu suchen.',
  );
  @override
  String get checking => 'Die Suche wird geprüft';
  @override
  String get offWhileChecking => 'Die Suche ist aus, solange sie geprüft wird';
  @override
  String get offUntilConfirmed =>
      'Die Suche ist aus, bis der Server sie bestätigt';
  @override
  String get offHere => 'Die Suche ist auf diesem Server aus';
  @override
  String get offForNow => 'Die Suche ist gerade aus';
  @override
  String get notAvailable =>
      'Die Suche ist auf diesem Server gerade nicht verfügbar';
  @override
  String get notChecked =>
      'Es ließ sich nicht prüfen, ob die Suche verfügbar ist';
  @override
  String get checkingAgain => 'Es wird noch einmal geprüft.';
  @override
  String get sendsNothing =>
      'Die Suche sendet nichts, bis der Server sie bestätigt.';
  @override
  String tryAfter(String time) => _say(
    'Versuche es nach $time Uhr noch einmal',
    'Versuchen Sie es nach $time Uhr noch einmal',
  );
  @override
  String get retry => 'Noch einmal versuchen';
  @override
  String get signInAgain => _say(
    'Melde dich noch einmal an, um zu suchen',
    'Melden Sie sich noch einmal an, um zu suchen',
  );
  @override
  String get staysSignedIn => _say(
    'Dein Konto bleibt auf diesem Gerät angemeldet.',
    'Ihr Konto bleibt auf diesem Gerät angemeldet.',
  );
  @override
  String get searching => 'Es wird gesucht';
  @override
  String resultsFor(String query) => 'Ergebnisse für „$query“';
  @override
  String get updating => 'Ergebnisse werden aktualisiert';
  @override
  String get loadingMore => 'Weitere Ergebnisse werden geladen';
  @override
  String get noMore =>
      'Weitere Ergebnisse sind für diese Suche nicht mehr verfügbar.';
  @override
  String get newSearch => 'Neue Suche beginnen';
  @override
  String get empty => 'In diesen Suchergebnissen sind keine Fotos.';
  @override
  String get emptyHint =>
      'Wenn Fotos fehlen, kann die Haushaltsleitung oder ein Admin den Suchindex neu aufbauen.';
  @override
  String get shortQuery => _say(
    'Versuche es mit einem ganzen Wort oder mindestens drei Buchstaben.',
    'Versuchen Sie es mit einem ganzen Wort oder mindestens drei Buchstaben.',
  );
  @override
  String get stillReading => _say(
    'Deine Fotos werden noch gelesen. Einige können hier fehlen.',
    'Ihre Fotos werden noch gelesen. Einige können hier fehlen.',
  );
  @override
  String get unavailable => 'Die Suche ist nicht verfügbar';
  @override
  String get failed => 'Etwas ist schiefgegangen';
  @override
  String showAllAlbums(int count) => 'Alle Alben anzeigen ($count)';
  @override
  String get backToResults => 'Zurück zu den Suchergebnissen';
}
