import '../byte_size.dart';
import 'send_copy_words_de.dart' show germanDevice;
import 'viewer_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanViewerWords extends ViewerWords {
  /// Creates the words.
  const GermanViewerWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _again =>
      _say('Versuche es noch einmal.', 'Versuchen Sie es noch einmal.');

  static String _in(ViewerPlace place) => switch (place) {
    ViewerPlace.library => 'in diesem Monat',
    ViewerPlace.album => 'in diesem Album',
  };

  @override
  String get photo => 'Foto';
  @override
  String get video => 'Video';
  @override
  String get motionPhoto => 'Foto mit Bewegung';
  @override
  String get playMotion => 'Bewegung abspielen';

  @override
  String get signInToGoOn => 'Melde dich noch einmal an, um weiterzumachen.';
  @override
  String position(int number, int? count) =>
      count == null ? 'Foto $number' : 'Foto $number von $count';
  @override
  String first(ViewerPlace place) => 'Erstes Foto ${_in(place)}';
  @override
  String last(ViewerPlace place) => 'Letztes Foto ${_in(place)}';
  @override
  String back(ViewerPlace place) => switch (place) {
    ViewerPlace.library => 'Zurück zur Mediathek',
    ViewerPlace.album => 'Zurück zum Album',
  };
  @override
  String get closePhoto => 'Foto schließen';
  @override
  String get next => 'Nächstes Foto';
  @override
  String get previous => 'Vorheriges Foto';
  @override
  String get zoomedIn => 'Vergrößert. Der Zoom lässt sich wieder zurücksetzen.';
  @override
  String get zoomIn => 'Vergrößern';
  @override
  String get resetZoom => 'Zoom zurücksetzen';
  @override
  String get picture => 'Vorschau des Fotos';
  @override
  String get loadingPhoto => 'Foto wird geladen';
  @override
  String get openingPhoto => 'Foto wird geöffnet';
  @override
  String get loadingVideo => 'Video wird geladen';
  @override
  String get loadingDetail => 'Volle Auflösung wird geladen …';
  @override
  String get detailFailed => 'Das Foto wurde nicht in voller Auflösung geladen';
  @override
  String get detailUnavailable =>
      'Dieses Foto gibt es hier nicht in voller Auflösung';
  @override
  String get shareLink => 'Link teilen';
  @override
  String get linkGives =>
      'Wer den Link hat, kann eine kleinere Kopie ohne Standort- und '
      'Kameradaten ansehen und herunterladen.';
  @override
  String get linkNoMotion => 'Die Bewegung ist nicht enthalten.';
  @override
  String get linkLasts => 'Gültigkeit';
  @override
  String linkDays(int days) => days == 1 ? '1 Tag' : '$days Tage';
  @override
  String get linkPassword => 'Passwort (optional)';
  @override
  String get linkPasswordRule => 'Mindestens 12 Zeichen';
  @override
  String get sharedLinks => 'Geteilte Links';
  @override
  String get noSharedLinks => 'Keine geteilten Links';
  @override
  String get linksOffline =>
      'Keine Verbindung. Die Links erscheinen, sobald der Server antwortet.';
  @override
  String endLinkOf(String date) => 'Link beenden: Foto vom $date';
  @override
  String get createLink => 'Link erstellen';
  @override
  String get sendLink => 'Link senden';
  @override
  String get copyLink => 'Link kopieren';
  @override
  String get linkCopied => 'Link kopiert';
  @override
  String get newLink => 'Neuer Link';
  @override
  String get endLink => 'Link beenden';
  @override
  String get linkEnded => 'Link beendet';
  @override
  String get linkNotEnded => 'Der Link konnte nicht beendet werden.';
  @override
  String get close => 'Schließen';
  @override
  String get link => 'Link';
  @override
  String get linkExists => _say(
    'Du hast hier schon einen Link. Seine Adresse kann nicht noch einmal '
        'angezeigt werden: Beende ihn oder erstelle einen neuen.',
    'Sie haben hier schon einen Link. Seine Adresse kann nicht noch einmal '
        'angezeigt werden: Beenden Sie ihn oder erstellen Sie einen neuen.',
  );
  @override
  String linkExpires(String date, {required bool password}) =>
      'Gültig bis $date${password ? ' · Passwort' : ''}';
  @override
  String get linkOffline =>
      'Keine Verbindung. Ein Link kann erstellt werden, sobald der Server '
      'antwortet.';
  @override
  String get linkNotMade => 'Der Link konnte nicht erstellt werden.';
  @override
  String get linkMayExist => _say(
    'Der Link wurde vielleicht erstellt. Seine Adresse kann niemand mehr '
        'sehen; beende ihn hier.',
    'Der Link wurde vielleicht erstellt. Seine Adresse kann niemand mehr '
        'sehen; beenden Sie ihn hier.',
  );
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get info => 'Fotoinfos';
  @override
  String get closeInfo => 'Fotoinfos schließen';
  @override
  String get takenFromFileName => 'Aus dem Dateinamen; Zeitzone unbekannt';
  @override
  String get takenFromFileTime =>
      'Kein Aufnahmedatum; zu diesem Zeitpunkt wurde die Datei hinzugefügt '
      'oder zuletzt geändert';
  @override
  String get loadingInfo => 'Fotoinfos werden geladen';
  @override
  String size(int bytes) => byteSize(bytes, comma: true);
  @override
  String get openInFiles => 'In Dateien öffnen';
  @override
  String get openingFiles => 'Dateien wird geöffnet …';
  @override
  String get fileFailed => 'Diese Datei konnte nicht geöffnet werden.';
  @override
  String get addToAlbum => 'Zu Album hinzufügen';
  @override
  String get removeFromAlbum => 'Aus Album entfernen';
  @override
  String get setCover => 'Als Albumcover verwenden';
  @override
  String get more => 'Weitere Aktionen';
  @override
  String get sendCopy => 'Kopie senden';
  @override
  String saveTo(String device) =>
      'Auf diesem ${germanDevice(device)} speichern';
  @override
  String get play => 'Abspielen';
  @override
  String get pause => 'Pause';
  @override
  String playedOf(String at, String end) => '$at von $end';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get remove => 'Entfernen';
  @override
  String get removing => 'Wird aus dem Album entfernt';

  @override
  String removalQuestion({
    required String album,
    required bool video,
    required bool clip,
    required bool others,
    required bool names,
    required String? adder,
  }) {
    final what = video ? 'Video' : 'Foto';
    final paired = clip ? ' samt Clip' : '';
    // A former member is named on the photo already; here it would not fit with large text.
    final by = others && adder != null ? ', hinzugefügt von $adder,' : '';
    return '$what$paired$by aus „$album“ entfernen? '
        'Es ${others ? 'wird nicht gelöscht' : 'bleibt in ${_say('deiner', 'Ihrer')} Mediathek'}.';
  }

  @override
  String get removeLater => _say(
    'Versuche es später noch einmal',
    'Versuchen Sie es später noch einmal',
  );
  @override
  String removalFailed(String? title) => 'Entfernen ging nicht.';
  @override
  String get addedByYou => _say('Von dir hinzugefügt', 'Von Ihnen hinzugefügt');
  @override
  String addedBy(String? name) =>
      'Hinzugefügt von ${name ?? 'einem früheren Mitglied'}';
  @override
  String get noMorePhotos => 'Keine weiteren Fotos';
  @override
  String loadingMonth(String month) => '$month wird geladen …';
  @override
  String monthFailed(String month, MonthFault fault, String? title) {
    final why = switch (fault) {
      MonthFault.busy => 'Es waren zu viele Anfragen.',
      MonthFault.gone => 'Diesen Monat gibt es nicht mehr.',
      MonthFault.offline => 'Dafür ist eine Verbindung zum Server nötig.',
      MonthFault.server => _again,
    };
    return '$month wurde nicht geladen. $why';
  }

  @override
  String get loadingMore => 'Weitere Fotos werden geladen …';
  @override
  String get moreFailed => 'Weitere Fotos wurden nicht geladen';
  @override
  String get notFound => 'Nicht gefunden';
  @override
  String notFoundWhy(String thing) {
    final what = switch (thing) {
      'album' => 'Dieses Album',
      'video' => 'Dieses Video',
      'clip' => 'Dieser Clip',
      _ => 'Dieses Foto',
    };
    return '$what ist in diesem Haushalt nicht verfügbar. Vielleicht wurde '
        '${thing == 'clip' ? 'er' : 'es'} gelöscht oder gehört jemand anderem.';
  }

  @override
  ({String title, String? detail}) problem(ViewerProblem problem) =>
      switch (problem) {
        ViewerProblem.info => (
          title: 'Die Fotoinfos wurden nicht geladen',
          detail: null,
        ),
        ViewerProblem.display => (
          title: 'Die Vorschau lässt sich nicht anzeigen',
          detail: null,
        ),
        ViewerProblem.open => (
          title: 'Dieses Foto ließ sich nicht öffnen',
          detail: null,
        ),
        ViewerProblem.play => (
          title: 'Dieses Video lässt sich nicht abspielen',
          detail: _say(
            'Prüfe deine Verbindung oder öffne das Video im Browser.',
            'Prüfen Sie Ihre Verbindung oder öffnen Sie das Video im Browser.',
          ),
        ),
        _ => (title: 'Die Vorschau wurde nicht geladen', detail: null),
      };
}
