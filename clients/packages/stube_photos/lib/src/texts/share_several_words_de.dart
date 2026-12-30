import 'share_several_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanShareSeveralWords extends ShareSeveralWords {
  /// Creates the words.
  const GermanShareSeveralWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _toTheApp => _say(
    'gehen an die App, die du auswählst',
    'gehen an die App, die Sie auswählen',
  );

  @override
  String title(int count, {required bool video}) => count == 1
      ? '1 ${video ? 'Video' : 'Foto'} teilen'
      : '$count ${video ? 'Objekte' : 'Fotos'} teilen';
  @override
  String get original => 'Original';
  @override
  String get preview => 'Vorschau';
  @override
  String get previewNote =>
      'Kleinere Kopien der Fotos $_toTheApp, ohne Standort und Kameradaten.';
  @override
  String get originalNote =>
      'Die Originaldateien $_toTheApp, unverändert. Der Standort kann '
      'darin stehen.';
  @override
  String get cleanedNote => 'Kopien ohne Standort und Kameradaten $_toTheApp.';
  @override
  String get videosNote =>
      'Videos werden als Original gesendet und können den Standort enthalten.';
  @override
  String get removeMetadata => 'Metadaten entfernen (nur JPEG)';
  @override
  String get removeMetadataNote =>
      'Das geht nur bei JPEG-Fotos. Lassen sich die Metadaten bei einem davon '
      'nicht entfernen, wird nichts geteilt.';
  @override
  String get chooseWhere => 'Ziel auswählen';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get back => 'Zurück';
  @override
  String preparing(int number, int total) =>
      '$number von $total wird vorbereitet';
  @override
  String get opening => 'Das Teilen-Menü wird geöffnet';
  @override
  String someReady(int ready, int total) =>
      '$ready von $total ${ready == 1 ? 'ist' : 'sind'} bereit. '
      '${ready == 1 ? 'Nur das' : 'Nur diese'} teilen?';
  @override
  String shareReady(int ready) => '$ready teilen';
  @override
  String get sharePreviews => 'Stattdessen Vorschau teilen';
  @override
  String sharedSome(int shared, int total) {
    final left = total - shared;
    return '$shared von $total geteilt. ${left == 1 ? 'Eines ließ sich nicht laden und bleibt' : 'Die anderen $left ließen sich nicht laden und bleiben'} ausgewählt.';
  }

  @override
  String tooLarge({required bool previews}) => previews
      ? _say(
          'Zu groß, um es auf einmal zu teilen. Wähle weniger Videos aus.',
          'Zu groß, um es auf einmal zu teilen. Wählen Sie weniger Videos aus.',
        )
      : _say(
          'Zu groß, um es auf einmal zu teilen. Wähle weniger aus oder teile die Vorschau.',
          'Zu groß, um es auf einmal zu teilen. Wählen Sie weniger aus oder teilen Sie die Vorschau.',
        );
  @override
  String notCleaned(int failed, int total) =>
      'Bei $failed von $total ließen sich die Metadaten nicht entfernen. '
      'Nichts wurde geteilt.';
  @override
  String get unconfirmed => _say(
    'Dein Gerät hat nicht gemeldet, ob sie gesendet wurden.',
    'Ihr Gerät hat nicht gemeldet, ob sie gesendet wurden.',
  );
  @override
  String get signInAgain => _say(
    'Melde dich wieder an, um zu teilen. Nichts wurde geteilt.',
    'Melden Sie sich wieder an, um zu teilen. Nichts wurde geteilt.',
  );
  @override
  String get unavailable =>
      'Diese Auswahl ist gerade nicht verfügbar. Nichts wurde geteilt.';
  @override
  String get failed => _say(
    'Die Auswahl ließ sich nicht vorbereiten. Nichts wurde geteilt. Versuche es noch einmal.',
    'Die Auswahl ließ sich nicht vorbereiten. Nichts wurde geteilt. Versuchen Sie es noch einmal.',
  );
}
