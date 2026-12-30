import 'package:stube_core/stube_core.dart';
import 'package:stube_ui/stube_ui.dart';

import '../album_contributions.dart' show AlbumAudience;
import 'album_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanAlbumWords extends AlbumWords {
  /// Creates the words.
  const GermanAlbumWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  static String _things(int count, {required bool video}) => count == 1
      ? '1 ${video ? 'Video' : 'Foto'}'
      : '$count ${video ? 'Objekte' : 'Fotos'}';

  @override
  String get albums => 'Alben';
  @override
  String get loading => 'Alben werden geladen';
  @override
  String get refreshing => 'Alben werden neu geladen';
  @override
  String get loadingMore => 'Weitere Alben werden geladen';
  @override
  String get loadMore => 'Weitere Alben laden';
  @override
  String get refresh => 'Alben neu laden';
  @override
  String get notLoaded => 'Die Alben konnten nicht geladen werden';
  @override
  String get opening => 'Album wird geöffnet';
  @override
  String get showAlbums => 'Alben anzeigen';
  @override
  String get tryLater => _say(
    'Versuche es später noch einmal',
    'Versuchen Sie es später noch einmal',
  );
  @override
  String get retry => 'Noch einmal versuchen';
  @override
  String get reload => 'Neu laden';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get signInToView => _say(
    'Melde dich noch einmal an, um deine Alben zu sehen.',
    'Melden Sie sich noch einmal an, um Ihre Alben zu sehen.',
  );
  @override
  String get signInAgain => 'Noch einmal anmelden';
  @override
  String get mine => 'Meine Alben';
  @override
  String get sharedWithMe => 'Mit mir geteilt';
  @override
  String get yours => _say('Deine Alben', 'Ihre Alben');
  @override
  String get sharedWithYou => _say('Mit dir geteilt', 'Mit Ihnen geteilt');
  @override
  String get sort => 'Alben sortieren';
  @override
  String get name => 'Name';
  @override
  String get recent => 'Neueste';
  @override
  String sortedBy({required bool name}) =>
      name ? 'Nach Name' : 'Neueste zuerst';
  @override
  String get showRecentFirst => 'Neueste zuerst anzeigen';
  @override
  String get sortByName => 'Alben nach Name sortieren';
  @override
  String get listOptions => 'Weitere Optionen für die Alben';
  @override
  String get find => 'Album suchen';
  @override
  String get clearSearch => 'Suche leeren';
  @override
  String matchesOf(int count) => count == 1
      ? 'Treffer nur aus dem ersten Album'
      : 'Treffer nur aus den ersten $count Alben';
  @override
  String get noMatch => 'Keine passenden Alben';
  @override
  String get nothingShared =>
      _say('Noch nichts mit dir geteilt', 'Noch nichts mit Ihnen geteilt');
  @override
  String get nothingSharedMeaning => _say(
    'Hier erscheinen Alben, die andere im Haushalt mit dir teilen.',
    'Hier erscheinen Alben, die andere im Haushalt mit Ihnen teilen.',
  );
  @override
  String get noAlbums => 'Noch keine Alben';
  @override
  String get noAlbumsMeaning => _say(
    'Hier erscheinen deine eigenen Alben.',
    'Hier erscheinen Ihre eigenen Alben.',
  );
  @override
  String get review => 'Vorschläge des Assistenten prüfen';
  @override
  String count(int items) => items == 1 ? '1 Objekt' : '$items Objekte';
  @override
  String get shared => 'Geteilt';
  @override
  String sharedBy(String name) => 'Geteilt von $name';
  @override
  String sharedBySpoken(String name) => 'geteilt von $name';
  @override
  String sharedWith(AlbumAudience? audience, List<String> people) {
    if (audience?.everyone ?? false) return 'Mit allen im Haushalt geteilt';
    return switch (people) {
      [] => shared,
      [final one] => 'Mit $one geteilt',
      [final one, final two] => 'Mit $one und $two geteilt',
      [final one, final two, final three] =>
        'Mit $one, $two und $three geteilt',
      [final one, final two, ...final others] =>
        'Mit $one, $two und ${others.length} weiteren geteilt',
    };
  }

  @override
  String get formerMember => 'Jemand, der nicht mehr dabei ist';
  @override
  String? newMark(PhotosAlbumSummary album) {
    if (album.neverOpened ?? false) return 'Neu';
    final count = album.newCount ?? 0;
    return count < 1 ? null : '${count > 99 ? '99+' : count} neu';
  }

  @override
  String actionsFor(String title) => 'Aktionen für „$title“';
  @override
  String get open => 'Öffnen';
  @override
  String get addPhotos => 'Fotos hinzufügen';
  @override
  String get shareAlbum => 'Album teilen';
  @override
  String get editAlbum => 'Album bearbeiten';
  @override
  String get leaveAlbum => 'Album verlassen';
  @override
  String get newAlbum => 'Neues Album';
  @override
  String get creating => 'Album wird erstellt';
  @override
  String creatingFor(int count) =>
      'Album wird erstellt, ${count > 1 ? 'Fotos werden' : 'Foto wird'} hinzugefügt';
  @override
  String adding(int count) =>
      '${count > 1 ? 'Fotos werden' : 'Foto wird'} hinzugefügt';
  @override
  String get loadingAlbum => 'Album wird geladen';
  @override
  String get deletingAlbum => 'Album wird gelöscht';
  @override
  String get savingAlbum => 'Album wird gespeichert';
  @override
  String createdWithout(String name, int count) =>
      '„$name“ wurde erstellt. ${_say('Versuche', 'Versuchen Sie')} es noch einmal, um ${count > 1 ? 'die Fotos' : 'das Foto'} zu diesem Album hinzuzufügen.';
  @override
  String get albumName => 'Name des Albums';
  @override
  String get nameLimit => 'Der Name braucht 1 bis 200 Zeichen.';
  @override
  String get description => 'Beschreibung';
  @override
  String get descriptionLimit => 'Höchstens 2000 Zeichen sind möglich.';
  @override
  String get photoOrder => 'Reihenfolge der Fotos';
  @override
  String get newestFirst => 'Neueste Fotos zuerst';
  @override
  String get oldestFirst => 'Älteste Fotos zuerst';
  @override
  String get addedFirst => 'Zuletzt hinzugefügte zuerst';
  @override
  String deleteQuestion(String title) =>
      '„$title“ löschen? Das lässt sich nicht rückgängig machen. Die Fotos bleiben in ${_say('deiner', 'Ihrer')} Mediathek.';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get done => 'Fertig';
  @override
  String get delete => 'Löschen';
  @override
  String get deleteAlbum => 'Album löschen';
  @override
  String get save => 'Speichern';
  @override
  String get create => 'Erstellen';
  @override
  String get createAndAdd => 'Erstellen und hinzufügen';
  @override
  String get backToAlbums => 'Zurück zu den Alben';
  @override
  String get backToAlbum => 'Zurück zum Album';
  @override
  String failure(StubeProblem? problem, String otherwise) {
    if (problem == null) return otherwise;
    final texts = formal ? const FormalGermanTexts() : const GermanTexts();
    final (:title, :detail) = texts.problem(
      problem.type,
      title: problem.title,
      detail: problem.detail,
    );
    return [title, ?detail].join('. ');
  }

  @override
  String get creationUnknown => _say(
    'Es ist nicht sicher, ob das Album erstellt wurde. Versuche es mit denselben Angaben noch einmal.',
    'Es ist nicht sicher, ob das Album erstellt wurde. Versuchen Sie es mit denselben Angaben noch einmal.',
  );
  @override
  String get changedElsewhere => _say(
    'Das Album wurde inzwischen woanders geändert. Versuche es noch einmal.',
    'Das Album wurde inzwischen woanders geändert. Versuchen Sie es noch einmal.',
  );
  @override
  String get notUpdated => _say(
    'Das Album konnte nicht geändert werden. Versuche es noch einmal.',
    'Das Album konnte nicht geändert werden. Versuchen Sie es noch einmal.',
  );
  @override
  String get notDeleted => _say(
    'Das Album konnte nicht gelöscht werden. Versuche es noch einmal.',
    'Das Album konnte nicht gelöscht werden. Versuchen Sie es noch einmal.',
  );
  @override
  String get add => 'Hinzufügen';
  @override
  String addTo(String title, String description) => [
    'Zu „$title“ hinzufügen',
    if (description.isNotEmpty) description,
  ].join(', ');
  @override
  String addCount(int count, {required bool video}) =>
      '${_things(count, video: video)} hinzufügen';
  @override
  String addQuestion(int count, String title, {required bool video}) =>
      '${_things(count, video: video)} zu „$title“ hinzufügen?';
  @override
  String added(
    List<AlbumAddResult> result,
    String title, {
    required bool video,
  }) {
    final unavailable = result
        .where((r) => r == AlbumAddResult.unavailable)
        .length;
    if (result.length > 1) {
      final there = result.length - unavailable;
      final all = _things(result.length, video: video);
      if (there == 0) return notAdded(null, result.length, video: video);
      final count = unavailable == 0 ? all : '$there von $all';
      final said = result.contains(AlbumAddResult.alreadyPresent)
          ? '$count ${there == 1 ? 'ist' : 'sind'} jetzt in „$title“'
          : '$count zu „$title“ hinzugefügt';
      return unavailable == 0 ? said : '$said. $unavailable nicht verfügbar.';
    }
    return switch (result.single) {
      AlbumAddResult.added => 'Zu „$title“ hinzugefügt',
      AlbumAddResult.alreadyPresent => 'Schon in „$title“',
      AlbumAddResult.unavailable => notAdded(null, 1, video: video),
    };
  }

  @override
  String notAdded(
    StubeProblem? problem,
    int count, {
    required bool video,
  }) => failure(
    problem,
    count > 1
        ? 'Die ${video ? 'Objekte' : 'Fotos'} konnten nicht hinzugefügt werden.'
        : 'Das ${video ? 'Video' : 'Foto'} konnte nicht hinzugefügt werden.',
  );
  @override
  String get sharedNotLoaded => _say(
    'Die mit dir geteilten Alben konnten nicht geladen werden.',
    'Die mit Ihnen geteilten Alben konnten nicht geladen werden.',
  );
  @override
  String get checkingAudience => 'Es wird geprüft, wer das Album sehen kann';
  @override
  String get audienceNotRead =>
      'Es ließ sich nicht prüfen, wer dieses Album sehen kann.';
  @override
  String get mayNotAdd => _say(
    'Zu diesem Album kannst du nichts hinzufügen.',
    'Zu diesem Album können Sie nichts hinzufügen.',
  );
  @override
  String whoSees(AlbumAudience audience, List<String> people) {
    if (audience.everyone) {
      return 'Alle im Haushalt können dieses Album sehen.';
    }
    return switch (people) {
      [] => _say(
        'Außer dir kann gerade niemand dieses Album sehen.',
        'Außer Ihnen kann gerade niemand dieses Album sehen.',
      ),
      [final one] => '$one kann dieses Album sehen.',
      [...final others, final last] =>
        '${others.join(', ')} und $last können dieses Album sehen.',
    };
  }

  @override
  String ownerMayShare(String? owner) =>
      '${owner ?? 'Die Person, der es gehört,'} kann es später mit weiteren Personen teilen.';
  @override
  String originalsSayWhere({required bool video}) =>
      'Wer das Album sieht, kann die Originale herunterladen. Darin steht, wo ${video ? 'sie aufgenommen wurden' : 'die Fotos aufgenommen wurden'}.';
  @override
  String get leftBehind => 'Zurückgelassene Alben';
  @override
  String get noneLeftBehind => 'Keine zurückgelassenen Alben';
  @override
  String get leftBehindMeaning =>
      'Die Personen, die diese Alben geteilt haben, sind nicht mehr im Haushalt. Deshalb kann nur die Haushaltsleitung sie löschen.';
  @override
  String seenBy(int people, {required bool everyone}) => everyone
      ? 'Alle im Haushalt sehen es'
      : people == 1
      ? '1 Person sieht es'
      : '$people Personen sehen es';
  @override
  String deleteOf(String title) => '„$title“ löschen';
  @override
  String deleteLeftBehind(String title) =>
      '„$title“ löschen? Danach sieht es niemand mehr. Fotos werden dabei nicht gelöscht.';
  @override
  String get deletingLeftBehind => 'Album wird gelöscht';
  @override
  String deleted(String title) => '„$title“ ist gelöscht.';
}
