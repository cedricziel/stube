import 'people_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanPeopleWords extends PeopleWords {
  /// Creates the words.
  const GermanPeopleWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  @override
  String get title => 'Personen';
  @override
  String get loading => 'Personen werden geladen';
  @override
  String get failed => 'Die Personen konnten nicht geladen werden';
  @override
  String get moreFailed => 'Weitere Personen konnten nicht geladen werden.';
  @override
  String get unnamed => 'Wer ist das?';
  @override
  String get none => 'Noch keine Personen';
  @override
  String get noneMeaning =>
      'Stube sucht in den Fotos des Haushalts nach Gesichtern. Wen es findet, '
      '${_say('siehst du', 'sehen Sie')} hier.';
  @override
  String get back => 'Zurück zu Personen';
  @override
  String get addName => 'Namen hinzufügen';
  @override
  String get rename => 'Umbenennen';
  @override
  String get name => 'Name';
  @override
  String get nameAudience =>
      'Den Namen sehen alle im Haushalt, die ein Foto dieser Person sehen.';
  @override
  String get nameMissing =>
      _say('Gib einen Namen ein', 'Geben Sie einen Namen ein');
  @override
  String nameLong(int most) => 'Höchstens $most Zeichen';
  @override
  String get nameUnusable =>
      'Dieser Name geht nicht. '
      '${_say('Versuche', 'Versuchen Sie')} einen anderen.';
  @override
  String nameChanged(String? now) =>
      'Diese Person wurde inzwischen geändert'
      '${now == null ? '' : ' und heißt jetzt $now'}. '
      '${_say('Speichere', 'Speichern Sie')} noch einmal, um '
      '${now == null ? 'diesen Namen zu nehmen' : 'den Namen zu ersetzen'}.';
  @override
  String get nameGone => 'Diese Person gibt es hier nicht mehr.';
  @override
  String get nameFailed =>
      'Der Name konnte nicht gespeichert werden. '
      '${_say('Versuche', 'Versuchen Sie')} es noch einmal.';
  @override
  String get save => 'Speichern';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String notThemTitle(int photos) => photos == 1
      ? 'Ist das jemand anderes?'
      : 'Zeigen diese $photos Fotos jemand anderen?';
  @override
  String notThemAbout(int photos) => photos == 1
      ? 'Stube nimmt dieses Foto für alle im Haushalt von der Seite und '
            'ordnet es dieser Person nicht wieder zu. In der Mediathek bleibt '
            'es.'
      : 'Stube nimmt diese Fotos für alle im Haushalt von der Seite und '
            'ordnet sie dieser Person nicht wieder zu. In der Mediathek '
            'bleiben sie.';
  @override
  String get notThemConfirm => 'Von dieser Seite nehmen';
  @override
  String notThemDone(int photos) => photos == 1
      ? '1 Foto gehört nicht mehr zu dieser Person'
      : '$photos Fotos gehören nicht mehr zu dieser Person';
  @override
  String get same => 'Dieselbe Person wie …';
  @override
  String get sameTitle => 'Wer ist dieselbe Person?';
  @override
  String get sameAbout =>
      '${_say('Wähle', 'Wählen Sie')} jemanden, der dieselbe Person ist. '
      'Stube zeigt dann alle Fotos auf einer Seite.';
  @override
  String get sameNobody => 'Es gibt noch niemand anderen.';
  @override
  String get backToPhotos => 'Zurück zu den Fotos';
  @override
  String get sameQuestion => 'Ist das dieselbe Person?';
  @override
  String sameDetail(String? name, String? other) {
    final who = name ?? other;
    final lost = name != null && other != null && name != other
        ? ' Der Name $other fällt weg.'
        : '';
    return 'Alle Fotos stehen dann für alle im Haushalt '
        '${who == null ? 'auf einer Seite' : 'unter $who'}.$lost '
        'Das lässt sich nicht rückgängig machen.';
  }

  @override
  String get sameConfirm => 'Ja, dieselbe Person';
  @override
  String get sameGone => 'Eine der beiden Personen gibt es hier nicht mehr.';
  @override
  String get failedAgain =>
      'Das hat nicht geklappt. ${_say('Versuche', 'Versuchen Sie')} es noch '
      'einmal.';
}
