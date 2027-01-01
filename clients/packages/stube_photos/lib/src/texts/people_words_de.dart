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

  @override
  String get facesTitle => 'Personen auf Fotos erkennen';
  @override
  String get facesAbout =>
      'Stube findet die Gesichter auf den Fotos des Haushalts. Mitglieder '
      'können dann hier Namen vergeben und die Fotos einer Person öffnen.';
  @override
  String get facesOn => 'Einschalten';
  @override
  String get facesOnQuestion => 'Personen auf Fotos erkennen?';
  @override
  String get facesOnDetail =>
      'Stube sucht in allen Fotos dieses Haushalts nach Gesichtern, auch in '
      'denen anderer Mitglieder, und speichert, wie jedes Gesicht aussieht. '
      '${_say('Frage vorher die Menschen auf deinen Fotos. Alles bleibt auf '
          'eurem Stube-Server.', 'Fragen Sie vorher die Menschen auf Ihren '
          'Fotos. Alles bleibt auf Ihrem Stube-Server.')} '
      'Mitglieder sehen nur Personen auf Fotos, die sie sehen dürfen, und '
      'Gäste sehen niemanden. '
      '${_say('Du kannst', 'Sie können')} es hier jederzeit ausschalten und im '
      'Web alles davon löschen.';
  @override
  String get facesKept =>
      'Die bisher gefundenen Gesichter und Namen sind noch gespeichert. '
      '${_say('Du kannst', 'Sie können')} sie im Web unter System → Suche '
      'löschen.';
  @override
  String get facesDeleting => 'Alle Gesichtsdaten werden gelöscht …';
  @override
  String get facesNoWorker =>
      'Personen lassen sich auf Fotos noch nicht finden, denn auf diesem '
      'Server ist der Foto-Dienst nicht eingerichtet.';
  @override
  String get facesWorkerGone =>
      'Der Foto-Dienst antwortet seit einiger Zeit nicht. So lange werden auf '
      'Fotos keine neuen Personen gefunden.';
  @override
  String get facesRefused => 'Das kann nur ändern, wer den Haushalt verwaltet.';
  @override
  String get facesOff => 'Personen nicht mehr erkennen';
  @override
  String get facesOffQuestion => 'Personen nicht mehr erkennen?';
  @override
  String get facesOffDetail =>
      'Stube sucht dann nicht mehr nach Gesichtern und zeigt niemandem im '
      'Haushalt mehr die Personen. Die Gesichter und Namen bleiben '
      'gespeichert, bis ${_say('du sie im Web löschst', 'Sie sie im Web löschen')}. '
      'Die Fotos bleiben, wie sie sind.';
  @override
  String get facesOffConfirm => 'Ausschalten';
  @override
  String get inPhoto => 'Auf diesem Foto';
  @override
  String facePlace(int place) => 'Wer ist das? Gesicht $place von links';
  @override
  String facesWithout(int faces) => faces == 1
      ? '1 Gesicht hat keinen Namen'
      : '$faces Gesichter haben keinen Namen';
  @override
  String get showFaces => 'Gesichter zeigen';
  @override
  String get hideFaces => 'Gesichter ausblenden';
  @override
  String get close => 'Schließen';
  @override
  String get showPhotos => 'Fotos zeigen';
  @override
  String get hidden => 'Ausgeblendet';
  @override
  String get somebodyElse => 'Jemand anderes';
  @override
  String get known => 'Personen mit Namen';
  @override
  String get nameEverywhere =>
      'Den Namen bekommen alle Fotos, die Stube von dieser Person gefunden '
      'hat, für alle im Haushalt, die sie sehen.';
  @override
  String get onlyThisFace =>
      'Das ändert nur dieses Gesicht. Wer im Haushalt das Foto sieht, sieht '
      'auch den Namen.';
  @override
  String joinsInto(String name) =>
      'Alle Fotos dieser Person stehen dann für alle im Haushalt unter $name. '
      'Das lässt sich nicht rückgängig machen.';
  @override
  String nameExists(String name) =>
      '$name gibt es schon. ${_say('Wähle die Person unten aus oder speichere', 'Wählen Sie die Person unten aus oder speichern Sie')} '
      'noch einmal, um jemand anderen mit diesem Namen hinzuzufügen.';
  @override
  String alreadyIs(String name) =>
      'Dieses Gesicht gehört schon zu $name. '
      '${_say('Speichere', 'Speichern Sie')} noch einmal, um jemand anderen '
      'mit diesem Namen hinzuzufügen.';
  @override
  String notKnown(String name) => 'Nicht $name, ich weiß nicht, wer';
  @override
  String savedAs(String name) => 'Als $name gespeichert';
  @override
  String takenFrom(String name) => 'Steht nicht mehr unter $name';
  @override
  String get faceChanged =>
      'Das hat sich inzwischen geändert. ${_say('Schließe das Fenster und sieh', 'Schließen Sie das Fenster und sehen Sie')} '
      'noch einmal nach.';
  @override
  String get faceRefused =>
      '${_say('Du kannst', 'Sie können')} in diesem Haushalt keine Personen '
      'ändern.';
}
