import 'package:stube_ui/stube_ui.dart';

import '../photos_library_failure.dart' show LibraryFault;
import '../photos_library_filter.dart' show PhotosLibraryFilter;
import '../photos_selection_action.dart' show PhotosSelectionKind;
import '../photos_send_copy.dart' show photosShareMaxItems;
import 'library_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanLibraryWords extends LibraryWords {
  /// Creates the words.
  const GermanLibraryWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _soon => _say(
    'Versuche es gleich noch einmal.',
    'Versuchen Sie es gleich noch einmal.',
  );

  static String _things(int count, {required bool video}) => count == 1
      ? '1 ${video ? 'Video' : 'Foto'}'
      : '$count ${video ? 'Objekte' : 'Fotos'}';

  @override
  String get albums => 'Alben';
  @override
  String get search => 'Suche';
  @override
  String get notOpened => 'Fotos wurde nicht geöffnet';
  @override
  String get notOpenedWhy =>
      'Diese Seite gehört zu einem anderen Konto oder Haushalt als dem angemeldeten. Deshalb wurde nichts geladen.';
  @override
  String filter(PhotosLibraryFilter filter) => switch (filter) {
    PhotosLibraryFilter.all => 'Alle',
    PhotosLibraryFilter.photos => 'Fotos',
    PhotosLibraryFilter.videos => 'Videos',
    PhotosLibraryFilter.favourites => 'Favoriten',
  };
  @override
  String nothingIn(PhotosLibraryFilter filter) => switch (filter) {
    PhotosLibraryFilter.all || PhotosLibraryFilter.photos => 'Noch keine Fotos',
    PhotosLibraryFilter.videos => 'Noch keine Videos',
    PhotosLibraryFilter.favourites => 'Noch keine Favoriten',
  };
  @override
  String get loading => 'Mediathek wird geladen';
  @override
  String get emptyMeaning =>
      'Hier erscheinen die Fotos aus der Mediathek des Haushalts.';
  @override
  String get backUp => 'Fotos sichern';
  @override
  String get turnedOff => 'Fotos ist ausgeschaltet';
  @override
  String get turnedOffMeaning => 'Fotos ist für diesen Haushalt ausgeschaltet.';
  @override
  ({String title, String detail}) problem(
    LibraryFault fault,
  ) => switch (fault) {
    LibraryFault.offline => (
      title: 'Der Server ist nicht erreichbar',
      detail: _say(
        'Prüfe deine Verbindung und versuche es noch einmal.',
        'Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.',
      ),
    ),
    LibraryFault.denied => (
      title: 'Kein Zugriff auf Fotos',
      detail: _say(
        'Bitte einen Admin des Haushalts um Zugriff.',
        'Bitten Sie einen Admin des Haushalts um Zugriff.',
      ),
    ),
    LibraryFault.tooLarge => (
      title: 'Mediathek zu groß',
      detail: 'In dieser Mediathek sind mehr Fotos, als die App anzeigen kann.',
    ),
    LibraryFault.busy => (title: 'Zu viele Anfragen', detail: _soon),
    LibraryFault.unavailable => (
      title: 'Fotos ist gerade nicht verfügbar',
      detail: _soon,
    ),
    LibraryFault.changed => (
      title: 'Die Mediathek hat sich geändert',
      detail: _say(
        'Versuche es noch einmal, um den neuesten Stand zu laden.',
        'Versuchen Sie es noch einmal, um den neuesten Stand zu laden.',
      ),
    ),
    LibraryFault.other => (
      title: 'Etwas ist schiefgegangen',
      detail: _say('Versuche es noch einmal.', 'Versuchen Sie es noch einmal.'),
    ),
  };
  @override
  String get signInToView => _say(
    'Melde dich noch einmal an, um deine Mediathek zu sehen.',
    'Melden Sie sich noch einmal an, um Ihre Mediathek zu sehen.',
  );
  @override
  String get signInAgain => 'Noch einmal anmelden';
  @override
  String items(int count, String number) =>
      '$number ${count == 1 ? 'Objekt' : 'Objekte'}';
  @override
  String get monthGone => 'Diesen Monat gibt es nicht mehr';
  @override
  String get monthOffline => 'Nur mit Verbindung zum Server zu sehen';
  @override
  String get monthNotAccessible =>
      'In diesem Monat sind keine Fotos zugänglich';
  @override
  String monthNotLoaded(String month, String note) =>
      '$month konnte nicht geladen werden. $note.';
  @override
  String get retry => 'Neu laden';
  @override
  String get select => 'Auswählen';
  @override
  String get open => 'Öffnen';
  @override
  String get next => 'Weiter';
  @override
  String get goToMonth => 'Zu einem Monat';
  @override
  String get previewClosed => 'Vorschau geschlossen';
  @override
  String selected(int count, {bool limit = false}) =>
      '$count ausgewählt${limit ? ' (Höchstzahl)' : ''}';
  @override
  String tooMany(int limit, {required bool video}) =>
      'Es lassen sich höchstens $limit ${video ? 'Objekte' : 'Fotos'} auf einmal auswählen.';
  @override
  String get tooManyToShare =>
      'Es lassen sich höchstens $photosShareMaxItems auf einmal teilen.';
  @override
  String actionsFor(int count, {required bool video}) =>
      'Aktionen für ${_things(count, video: video)}';
  @override
  String action(PhotosSelectionKind kind) => switch (kind) {
    PhotosSelectionKind.share => 'Teilen',
    PhotosSelectionKind.addToAlbum => 'Zu Album hinzufügen',
    PhotosSelectionKind.removeFromAlbum => 'Aus Album entfernen',
    PhotosSelectionKind.saveZip => 'ZIP speichern …',
    PhotosSelectionKind.saveZipToFiles => 'ZIP in „Dateien“ speichern',
  };
  @override
  String actionShown(PhotosSelectionKind kind) => switch (kind) {
    PhotosSelectionKind.share => 'Teilen',
    PhotosSelectionKind.addToAlbum => 'Zu Album',
    PhotosSelectionKind.removeFromAlbum => 'Entfernen',
    PhotosSelectionKind.saveZip ||
    PhotosSelectionKind.saveZipToFiles => 'ZIP speichern',
  };
  @override
  String actionShort(PhotosSelectionKind kind) => switch (kind) {
    PhotosSelectionKind.share => 'Teilen',
    PhotosSelectionKind.addToAlbum => 'Album',
    PhotosSelectionKind.removeFromAlbum => 'Entfernen',
    PhotosSelectionKind.saveZip || PhotosSelectionKind.saveZipToFiles => 'ZIP',
  };

  static String? _length(Duration? length) {
    final total = length?.inSeconds ?? 0;
    if (total <= 0) return null;
    String unit(int count, String name) =>
        '$count $name${count == 1 ? '' : 'n'}';
    return [
      if (total >= 3600) unit(total ~/ 3600, 'Stunde'),
      if (total % 3600 >= 60) unit(total % 3600 ~/ 60, 'Minute'),
      if (total % 60 > 0) unit(total % 60, 'Sekunde'),
    ].join(' ');
  }

  @override
  String caption(StubeMediaItem item) => [
    ?item.caption,
    if (item.failed) 'nicht geladen',
    if (item.video) 'Video' else if (item.hasMotion) 'Foto mit Bewegung',
    if (item.video) ?_length(item.duration),
    if (item.favourite) 'Favorit',
    if (item.isNew) 'neu',
  ].join(', ');
  @override
  String tile(String caption, {required bool video, required bool? selected}) =>
      switch (selected) {
        null => video ? '$caption, öffnen' : 'Foto, $caption, öffnen',
        false => '${video ? 'Video' : 'Foto'} auswählen, $caption',
        true => '${video ? 'Video' : 'Foto'} abwählen, $caption',
      };
  @override
  String retryTile(String caption) => 'Kleines Bild neu laden, $caption';
}
