import 'package:material_ui/material_ui.dart'
    show DateUtils, MaterialLocalizations;
import 'package:stube_core/stube_core.dart';

import 'album_page_words.dart';
import 'album_words_de.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanAlbumPageWords extends AlbumPageWords {
  /// Creates the words.
  const GermanAlbumPageWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  String get _again =>
      _say('Versuche es noch einmal.', 'Versuchen Sie es noch einmal.');

  String _failure(StubeProblem? problem, String otherwise) =>
      GermanAlbumWords(formal: formal).failure(problem, otherwise);

  static String _things(int count, {required bool video}) => count == 1
      ? '1 ${video ? 'Video' : 'Foto'}'
      : '$count ${video ? 'Objekte' : 'Fotos'}';

  @override
  String get loading => 'Inhalt des Albums wird geladen';
  @override
  String get refreshing => 'Inhalt des Albums wird neu geladen';
  @override
  String get loadingMore => 'Mehr aus dem Album wird geladen';
  @override
  String get loadMore => 'Mehr aus dem Album laden';
  @override
  String get refresh => 'Inhalt des Albums neu laden';
  @override
  String get notLoaded => 'Die Fotos konnten nicht geladen werden';
  @override
  String get noAnswerWhy => formal
      ? 'Prüfen Sie Ihre Verbindung und versuchen Sie es noch einmal.'
      : 'Prüfe deine Verbindung und versuche es noch einmal.';
  @override
  String get notLoadedWhy => formal
      ? 'Versuchen Sie es gleich noch einmal.'
      : 'Versuche es gleich noch einmal.';
  @override
  String get checkingAccess => 'Der Zugriff auf das Album wird geprüft';

  @override
  String share(String title) => 'Album „$title“ teilen';
  @override
  String edit(String title) => 'Album „$title“ bearbeiten';
  @override
  String get selectPhotos => 'Fotos auswählen';
  @override
  String get favouritesOnly => 'Nur Favoriten anzeigen';
  @override
  String get showAll => 'Alles anzeigen';
  @override
  String get noFavourites => 'Keine Favoriten unter den geladenen Objekten';
  @override
  String get noFavouritesMeaning => _say(
    'Mit „Alles anzeigen“ siehst du den Rest des Albums.',
    'Mit „Alles anzeigen“ sehen Sie den Rest des Albums.',
  );
  @override
  String get empty => 'Keine Fotos in diesem Album';
  @override
  String emptyMeaning({required bool mayAdd}) => mayAdd
      ? 'Hier erscheinen Fotos, die zu diesem Album hinzugefügt werden.'
      : 'Hier erscheinen Fotos, die in diesem Album geteilt werden.';
  @override
  String tile(int number, {required bool photo}) =>
      '${photo ? 'Foto' : 'Objekt'} $number';

  @override
  String get more => 'Mehr';
  @override
  String get showDescription => 'Beschreibung anzeigen';
  @override
  String get less => 'Weniger';
  @override
  String get hideDescription => 'Beschreibung ausblenden';
  @override
  String get notShared => 'Mit niemandem im Haushalt geteilt';
  @override
  String get onlyYou =>
      'Auf Stube gesichert · nur ${_say('du siehst', 'Sie sehen')} es';
  @override
  String days(DateTime first, DateTime last, MaterialLocalizations dates) {
    final month = dates.formatMonthYear(first);
    if (first == last) return '${first.day}. $month';
    if (DateUtils.isSameMonth(first, last)) {
      return '${first.day}.–${last.day}. $month';
    }
    return '${dates.formatShortDate(first)} – ${dates.formatShortDate(last)}';
  }

  @override
  String get gone => 'Dieses Foto ist nicht mehr in diesem Album verfügbar.';
  @override
  String removed(String title) => 'Aus „$title“ entfernt';
  @override
  String removedCount(
    int count,
    String title, {
    required bool video,
    required int kept,
  }) {
    final said = '${_things(count, video: video)} aus „$title“ entfernt';
    return kept == 0
        ? said
        : '$said. $kept ${kept == 1 ? 'ließ' : 'ließen'} sich nicht entfernen.';
  }

  @override
  String removeQuestion(
    int count,
    String title, {
    required bool video,
    required bool own,
  }) {
    final one = count == 1;
    final stays = one
        ? 'Das ${video ? 'Video' : 'Foto'} bleibt'
        : 'Die ${video ? 'Objekte' : 'Fotos'} bleiben';
    final where = own
        ? 'in ${_say('deiner', 'Ihrer')} Mediathek'
        : one
        ? 'in der Mediathek der Person, die es hinzugefügt hat'
        : 'in der Mediathek der Personen, die sie hinzugefügt haben';
    return '${_things(count, video: video)} aus „$title“ entfernen? '
        '$stays $where.';
  }

  @override
  String notRemoved(StubeProblem? problem) =>
      _failure(problem, 'Die Fotos konnten nicht entfernt werden. $_again');
  @override
  String onlyOwn({required bool owned, required bool shares}) => owned
      ? 'Nur ${_say('deine', 'Ihre')} eigenen Fotos lassen sich '
            '${shares ? 'teilen oder ' : ''}zu einem anderen Album hinzufügen.'
      : 'Nur Fotos, die ${_say('du hinzugefügt hast', 'Sie hinzugefügt haben')}, lassen sich '
            '${shares ? 'teilen, ' : ''}entfernen oder zu einem anderen Album hinzufügen.';

  @override
  String get setCover => 'Als Albumcover verwenden';
  @override
  String get coverNow => 'Jetzt';
  @override
  String get coverAfter => 'Danach';
  @override
  String get coverSeenByAll =>
      'Alle, mit denen das Album geteilt ist, sehen das neue Cover.';
  @override
  String get useNewest => 'Neuestes Foto verwenden';
  @override
  String get isCover => 'Das ist das Cover';
  @override
  String get makeCover => 'Als Cover verwenden';
  @override
  String get coverChanged => 'Cover geändert';
  @override
  String get undo => 'Rückgängig';
  @override
  String get coverNotRestored =>
      'Das vorige Cover konnte nicht wiederhergestellt werden';
  @override
  String coverNotSet(StubeProblem? problem) => problem?.status == 412
      ? 'Das Album wurde inzwischen woanders geändert'
      : _failure(problem, 'Das Cover konnte nicht geändert werden');

  @override
  String leaveQuestion(
    String title, {
    required bool stays,
    required bool forGood,
    required AlbumOwnPhotos? own,
  }) {
    final question = '„$title“ verlassen?';
    if (stays) {
      return '$question Es ist auch mit allen im Haushalt geteilt. '
          '${_say('Deshalb siehst du es weiterhin.', 'Deshalb sehen Sie es weiterhin.')}';
    }
    String added(String which) =>
        '$which ${_say('du hinzugefügt hast', 'Sie hinzugefügt haben')}';
    final photos = switch (own) {
      null || (count: 0, video: _, complete: true) => null,
      (count: 0, video: _, complete: false) => added('Fotos, die'),
      (:final count, :final video, complete: false) => added(
        'Mindestens ${_things(count, video: video)}, ${count == 1 ? 'das' : 'die'}',
      ),
      (count: 1, :final video, complete: true) => added(
        'Das ${video ? 'Video' : 'Foto'}, das',
      ),
      (:final count, :final video, complete: true) => added(
        'Die ${_things(count, video: video)}, die',
      ),
    };
    final you = _say('dir', 'Ihnen');
    return [
      question,
      _say(
        'Danach siehst du es nicht mehr.',
        'Danach sehen Sie es nicht mehr.',
      ),
      if (photos != null)
        forGood
            ? '$photos, sehen andere dann nicht mehr.'
            : '$photos, sehen andere erst wieder, wenn das Album noch einmal mit $you geteilt wird.',
      if (forGood)
        'Niemand kann es noch einmal mit $you teilen. Das lässt sich nicht rückgängig machen.',
    ].join(' ');
  }

  @override
  String cannotLeave(String title) =>
      '„$title“ ist mit allen im Haushalt geteilt. '
      '${_say('Deshalb kannst du es nicht verlassen.', 'Deshalb können Sie es nicht verlassen.')}';
  @override
  String notLeft(StubeProblem? problem) =>
      _failure(problem, 'Das Album konnte nicht verlassen werden. $_again');
  @override
  String get checkingShares => 'Es wird geprüft, wie das Album geteilt ist';
  @override
  String get leaving => 'Das Album wird verlassen';
  @override
  String get leave => 'Verlassen';
  @override
  String get ok => 'OK';

  @override
  String get review => 'Album prüfen';
  @override
  String get checkingSuggestion => 'Vorschlag wird geprüft';
  @override
  String get noSuggestion => 'Vorschlag nicht verfügbar';
  @override
  String get openAlbum => 'Album öffnen';
  @override
  String get albumId => 'Album-ID';
  @override
  String get server => 'Server';
  @override
  String get account => 'Konto';
  @override
  String get household => 'Haushalt';
}
