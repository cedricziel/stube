import '../byte_size.dart';
import '../import/album_guard.dart' show AlbumViewers;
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
      'Stube Photos kann nicht prüfen, wer dieses Album sehen kann. $_join';
  static String _viewers(AlbumViewers viewers) {
    if (viewers.everyone) {
      return 'allen im Haushalt geteilt, auch mit Personen, die später dazukommen';
    }
    final AlbumViewers(:names, :others) = viewers;
    final first = names.isEmpty;
    final all = [
      ...names,
      if (others == 1) first ? 'einer Person' : 'einer weiteren Person',
      if (others > 1) first ? '$others Personen' : '$others weiteren Personen',
    ];
    final said = all.length == 1
        ? all.single
        : '${all.take(all.length - 1).join(', ')} und ${all.last}';
    return '$said geteilt';
  }

  String get _more =>
      ' Wem es gehört, kann es später mit mehr Personen teilen.';
  String get _join =>
      'Alle, die es sehen können, sehen dann auch die Fotos, die '
      '${_say('du hinzufügst', 'Sie hinzufügen')}, und deren Standort.';
  @override
  String audienceShared({required bool theirs}) =>
      'Dieses Album ist geteilt. $_join${theirs ? _more : ''}';
  @override
  String audienceNamed(AlbumViewers viewers, {required bool theirs}) =>
      'Dieses Album ist mit ${_viewers(viewers)}. $_join${theirs ? _more : ''}';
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
  @override
  String get openOrSignIn => _say(
    'Öffne zuerst ein Konto oder melde dich an.',
    'Öffnen Sie zuerst ein Konto oder melden Sie sich an.',
  );
  @override
  String get notTaken => _say(
    'Stube konnte das Geteilte nicht annehmen. Versuche, weniger Objekte auf einmal zu teilen.',
    'Stube konnte das Geteilte nicht annehmen. Versuchen Sie, weniger Objekte auf einmal zu teilen.',
  );
  @override
  String get busyWaiting =>
      'Stube Photos ist mit diesem Konto beschäftigt. Die geteilten Objekte warten.';
  @override
  String get busyGaveUp => _say(
    'Stube Photos ist noch mit diesem Konto beschäftigt. Nichts wurde gesendet. Teile die Objekte gleich noch einmal.',
    'Stube Photos ist noch mit diesem Konto beschäftigt. Nichts wurde gesendet. Teilen Sie die Objekte gleich noch einmal.',
  );
  @override
  String get notReady =>
      'Stube Photos kann gerade nichts Geteiltes hinzufügen. Nichts wurde gesendet.';
  @override
  String get earlierWaiting => _say(
    'Früher Geteiltes wartet noch. Füge es zuerst hinzu oder brich es ab.',
    'Früher Geteiltes wartet noch. Fügen Sie es zuerst hinzu oder brechen Sie es ab.',
  );
  @override
  String get allTooSlow =>
      'Die geteilten Objekte ließen sich nicht rechtzeitig öffnen. Nichts wurde gesendet.';
  @override
  String get noneAdded =>
      'Keines der geteilten Objekte konnte hinzugefügt werden. Nichts wurde gesendet.';
  @override
  String failed({required bool confirmed}) => confirmed
      ? 'Das Hinzufügen der geteilten Objekte wurde nicht fertig. Was eingereiht wurde, bleibt unter Geteilte Fotos.'
      : 'Das Geteilte konnte nicht hinzugefügt werden. Nichts wurde gesendet.';
  @override
  String get copiesStay =>
      'Stube konnte die Kopien der geteilten Objekte gerade nicht entfernen. Sie werden später entfernt.';
  @override
  String get accountChanged =>
      'Das Konto hat gewechselt, deshalb wurden die geteilten Objekte nicht hinzugefügt.';
  @override
  String get alreadyDecided => 'Über das Geteilte wurde schon entschieden.';
  @override
  String get notAdded =>
      'Die geteilten Objekte konnten nicht hinzugefügt werden.';
  @override
  String notTakenFor(Ineligible reason) => switch (reason) {
    Ineligible.noAccount => _say(
      'Melde dich bei Stube an, um geteilte Fotos hinzuzufügen.',
      'Melden Sie sich bei Stube an, um geteilte Fotos hinzuzufügen.',
    ),
    Ineligible.noHousehold => _say(
      'Wähle in Stube einen Haushalt, bevor du geteilte Fotos hinzufügst.',
      'Wählen Sie in Stube einen Haushalt, bevor Sie geteilte Fotos hinzufügen.',
    ),
    Ineligible.moduleOff => 'Photos ist in Stube nicht eingeschaltet.',
    Ineligible.signedOut ||
    Ineligible.householdChanged ||
    Ineligible.generationChanged => accountChanged,
    Ineligible.shareEnded => 'Das Teilen endete, bevor kopiert wurde.',
    Ineligible.unavailable => 'Stube konnte die geteilten Objekte nicht lesen. Nichts wurde hinzugefügt.',
    _ => notAdded,
  };
}
