import 'archive_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanArchiveWords extends ArchiveWords {
  /// Creates the words.
  const GermanArchiveWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  @override
  String question(int? chosen) {
    final what = switch (chosen) {
      null => 'Das ganze Album wird',
      1 => 'Das ausgewählte Objekt wird',
      _ => 'Die $chosen ausgewählten Objekte werden',
    };
    return '$what als ZIP gespeichert. Die Originale können den Aufnahmeort enthalten. '
        'Wird etwas ausgelassen, steht das in einer Notiz im ZIP.';
  }

  @override
  String get prepare => 'ZIP vorbereiten';
  @override
  String get preparing => 'ZIP wird vorbereitet …';
  @override
  String downloading(int items, int megabytes) =>
      '${items == 1 ? '1 Objekt wird' : '$items Objekte werden'} geladen (etwa $megabytes MB) …';
  @override
  String chooseWhere(String name) => _say(
    'Wähle, wo $name gespeichert werden soll.',
    'Wählen Sie, wo $name gespeichert werden soll.',
  );
  @override
  String get newName =>
      '${_say('Wähle', 'Wählen Sie')} einen neuen Namen für das ZIP. Hub überschreibt keine vorhandenen Dateien.';
  @override
  String get saved =>
      'ZIP gespeichert. Wurde etwas ausgelassen, steht es im ZIP in der Datei _stube-skipped.txt.';
  @override
  String get cancelled => 'Speichern abgebrochen';
  @override
  String get nothing => 'In diesem Album gibt es nichts zu speichern.';
  @override
  String get failed =>
      'Das ZIP konnte nicht gespeichert werden. ${_say('Lade die Fotos neu, prüfe deine Verbindung und den freien Speicherplatz und versuche es dann noch einmal.', 'Laden Sie die Fotos neu, prüfen Sie Ihre Verbindung und den freien Speicherplatz und versuchen Sie es dann noch einmal.')}';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get done => 'Fertig';
  @override
  String get backToAlbum => 'Zurück zum Album';
  @override
  String get backToSelection => 'Zurück zur Auswahl';
}
