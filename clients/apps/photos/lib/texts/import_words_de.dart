import '../byte_size.dart';
import '../import/foreground_import.dart'
    show LibraryCheck, LibraryCheckOutcome;
import '../import/import_gate.dart' show ImportRecoveryOutcome;
import 'import_words.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanImportWords extends ImportWords {
  /// Creates the words.
  const GermanImportWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;
  String get _again =>
      _say('Versuche es noch einmal.', 'Versuchen Sie es noch einmal.');
  String get _yourLibrary => _say('deiner Mediathek', 'Ihrer Mediathek');

  @override
  String get title => 'Geteilte Fotos';
  @override
  String get noAccount => 'Kein Konto ist geöffnet';
  @override
  String get noAccountNote => _say(
    'Melde dich an, um zu sehen, was gerade hinzugefügt wird.',
    'Melden Sie sich an, um zu sehen, was gerade hinzugefügt wird.',
  );
  @override
  String get reading => _say(
    'Deine geteilten Fotos werden gelesen',
    'Ihre geteilten Fotos werden gelesen',
  );
  @override
  String get unread => _say(
    'Deine geteilten Fotos ließen sich nicht lesen',
    'Ihre geteilten Fotos ließen sich nicht lesen',
  );
  @override
  String get unreadNote =>
      'Was gerade hinzugefügt wird, ist im Moment nicht bekannt.';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get tryingAgain => 'Wird noch einmal versucht';
  @override
  String get empty => 'Nichts wird hinzugefügt';
  @override
  String get emptyNote => _say(
    'Fotos und Videos, die du mit Stube teilst, stehen hier, während sie hinzugefügt werden.',
    'Fotos und Videos, die Sie mit Stube teilen, stehen hier, während sie hinzugefügt werden.',
  );
  @override
  String get outOfDate => _say(
    'Deine geteilten Fotos ließen sich nicht aktualisieren. Was du siehst, ist vielleicht veraltet.',
    'Ihre geteilten Fotos ließen sich nicht aktualisieren. Was Sie sehen, ist vielleicht veraltet.',
  );

  @override
  String counts(int added, int total, int leftOut) =>
      '$added von $total hinzugefügt${leftOut > 0 ? ' · $leftOut ausgelassen' : ''}';
  @override
  String stoppedAfter(String counts) => 'Vor dem Abbrechen: $counts';
  @override
  String get stoppedBefore => 'Nichts war hinzugefügt';
  @override
  String get cancelling => 'Wird abgebrochen';
  @override
  String get queued => 'Wartet auf die Übertragung davor';
  @override
  String get preparing => 'Wird vorbereitet';
  @override
  String get planning => 'Es wird geprüft, was schon in $_yourLibrary ist';
  @override
  String get uploading => 'Wird hochgeladen';
  @override
  String paused(String why) => 'Angehalten. $why';
  @override
  String get done => 'Fertig';
  @override
  String get cancelled => 'Abgebrochen';
  @override
  String shared(String when) => 'Geteilt $when';
  @override
  String get goesOn => _say(
    'Das geht auch weiter, wenn du Stube Photos verlässt.',
    'Das geht auch weiter, wenn Sie Stube Photos verlassen.',
  );
  @override
  String get goesOnLater => _say(
    'Wenn du Stube Photos verlässt, geht das beim nächsten Öffnen weiter.',
    'Wenn Sie Stube Photos verlassen, geht das beim nächsten Öffnen weiter.',
  );
  @override
  String get cancelFailed => 'Das Abbrechen hat nicht geklappt. $_again';
  @override
  String get copiesLeft => 'Vorübergehende Kopien ließen sich nicht entfernen.';
  @override
  String get working => 'Einen Moment…';
  @override
  String get tryThatAgain => 'Das hat nicht geklappt. $_again';
  @override
  String get checkLibrary => 'In der Mediathek nachsehen';
  @override
  String get showFiles => 'Dateien anzeigen';
  @override
  String get hideFiles => 'Dateien ausblenden';
  @override
  String get removeCopies => 'Vorübergehende Kopien entfernen';
  @override
  String get addAnyway => 'Trotzdem hinzufügen';
  @override
  String get anotherAlbum => 'Anderes Album wählen';
  @override
  String get skipAlbum => 'Album auslassen';
  @override
  String get importAnyway => 'Trotzdem dort ablegen';
  @override
  String get newFolder => 'Neuen privaten Ordner nehmen';
  @override
  String mobileData(int? left) =>
      'Mobile Daten für diese Übertragung verwenden'
      '${left == null ? '' : ' (${byteSize(left, comma: true)})'}';
  @override
  String get retry => 'Noch einmal versuchen';
  @override
  String get discard => 'Verwerfen';
  @override
  String get resume => 'Fortsetzen';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get cancelAgain => 'Noch einmal abbrechen';
  @override
  String get close => 'Schließen';
  @override
  String get albumChanged => _say(
    'Das Album hat sich geändert. Wähle ein anderes Album oder lass das Album aus.',
    'Das Album hat sich geändert. Wählen Sie ein anderes Album oder lassen Sie das Album aus.',
  );
  @override
  String get folderChanged => _say(
    'Wer den Ordner sehen kann, hat sich geändert. Sieh ihn dir noch einmal an, bevor du etwas darin ablegst.',
    'Wer den Ordner sehen kann, hat sich geändert. Sehen Sie ihn sich noch einmal an, bevor Sie etwas darin ablegen.',
  );
  @override
  String get folderUnreadable =>
      'Der Ordner ließ sich gerade nicht prüfen. Nichts wurde hinzugefügt.';
  @override
  String get noPrivateFolder =>
      'Ein Ordner darüber ist geteilt, deshalb wäre auch ein neuer Ordner hier '
      'geteilt. Es wurde keiner angelegt.';
  @override
  String get notWaiting =>
      'Diese Übertragung wartet auf keine Entscheidung mehr.';
  @override
  String get discardAllTitle => 'Verwerfen, was nicht fertig wurde?';
  @override
  String discardAllNote({required bool maybeAdded}) =>
      'Die Kopien, die Stube Photos behalten hat, werden gelöscht. Die Originale bleiben, wo sie sind.'
      '${maybeAdded ? ' Manche sind vielleicht schon in $_yourLibrary.' : ''}';
  @override
  String library(LibraryCheck result) => switch (result.outcome) {
    LibraryCheckOutcome.checked when result.notFound == 0 =>
      result.found == 1
          ? 'Die Datei ist in $_yourLibrary.'
          : 'Alle ${result.found} Dateien sind in $_yourLibrary.',
    LibraryCheckOutcome.checked =>
      '${result.notFound == 1 ? '1 Datei' : '${result.notFound} Dateien'} nicht '
          'in $_yourLibrary gefunden, ${result.found} gefunden. Was fehlt, wird '
          'vielleicht noch verarbeitet, ist ausgeblendet oder liegt im Papierkorb.',
    LibraryCheckOutcome.nothing =>
      'In dieser Übertragung gibt es nichts nachzusehen.',
    LibraryCheckOutcome.notNow => 'Diese Übertragung ist noch nicht fertig.',
    LibraryCheckOutcome.denied =>
      'Dieses Konto darf nicht in der Mediathek nachsehen.',
    LibraryCheckOutcome.rateLimited => _say(
      'Stube ist ausgelastet. Versuche es gleich noch einmal.',
      'Stube ist ausgelastet. Versuchen Sie es gleich noch einmal.',
    ),
    LibraryCheckOutcome.couldNotCheck => 'Die Mediathek ließ sich nicht prüfen. Das heißt nicht, dass die Dateien fehlen.',
  };

  @override
  String get albumGone => _say(
    'Dieses Album gibt es nicht mehr. Wähle ein anderes Album oder lass das Album aus.',
    'Dieses Album gibt es nicht mehr. Wählen Sie ein anderes Album oder lassen Sie das Album aus.',
  );
  @override
  String addAnywayTitle(String? name) => name == null
      ? 'Trotzdem zu diesem Album hinzufügen?'
      : 'Trotzdem zu „$name“ hinzufügen?';
  @override
  String get noOtherAlbum => 'Es gibt kein anderes Album dafür.';
  @override
  String get useAlbum => 'Dieses Album nehmen';
  @override
  String get skipAlbumTitle => 'Album auslassen?';
  @override
  String get skipAlbumNote =>
      'Die Fotos bleiben in $_yourLibrary. Fotos aus dieser Übertragung, die '
      'schon im Album sind, bleiben dort; die anderen kommen in kein Album.';
  @override
  String get importAnywayTitle => 'Trotzdem im geteilten Ordner ablegen?';
  static String _folder(String? name) => name == null || name.isEmpty
      ? 'Der Ordner für Geteiltes'
      : 'Der Ordner „$name“';
  @override
  String importAnywayNote(String? folder) =>
      '${_folder(folder)} ist für andere sichtbar. Fotos, die dort abgelegt '
      'werden, sind es auch, mit ihrem Standort.';
  @override
  String get newFolderTitle => 'Einen neuen privaten Ordner nehmen?';
  @override
  String newFolderNote(String? folder) =>
      'Stube Photos legt einen neuen Ordner an, der nicht geteilt ist, und legt '
      'die Fotos dort ab. ${_folder(folder)} und sein Inhalt bleiben, wie sie sind.';
  @override
  String get useNewFolder => 'Neuen Ordner nehmen';

  @override
  String get readingFiles => 'Die Dateien werden gelesen';
  @override
  String get filesUnread => 'Die Dateien ließen sich nicht lesen.';
  @override
  String get filesGoOn =>
      'Geht von selbst weiter, solange Stube Photos offen ist.';
  @override
  String get nothingChanged =>
      'Nichts wurde geändert. Die Übertragung ist schon weiter.';
  @override
  String get retryAll => 'Alle noch einmal versuchen';
  @override
  String get discardTitle => 'Diese Datei verwerfen?';
  @override
  String discardNote({required bool maybeAdded}) =>
      'Die Kopie, die Stube Photos behalten hat, wird gelöscht. Das Original bleibt, wo es ist.'
      '${maybeAdded ? ' Die Datei ist vielleicht schon in $_yourLibrary.' : ''}';
  @override
  String retryNamed(String file) => '$file noch einmal versuchen';
  @override
  String discardNamed(String file) => '$file verwerfen';
  @override
  String unnamed(int position, int total, {required bool video}) =>
      '${video ? 'Video' : 'Foto'} $position von $total';
  @override
  String get leftOut => 'Ausgelassen';
  @override
  String get twice => 'Dieselbe Datei war zweimal dabei.';
  @override
  String get tooLarge => 'Zu groß';
  @override
  String get tooLargeNote => 'So große Dateien nimmt Stube nicht an.';
  @override
  String get stopped => 'Das Hinzufügen wurde abgebrochen.';
  @override
  String get needsYou => _say('Braucht dich', 'Braucht Sie');
  @override
  String get notAdded => 'Diese Datei konnte nicht hinzugefügt werden.';
  @override
  String get waiting => 'Wartet';
  @override
  String get waitingForConnection => 'Wartet auf eine Verbindung.';
  @override
  String get sendingAgain =>
      'Bei Stube ging etwas Hochgeladenes verloren. Es wird noch einmal gesendet.';
  @override
  String get alreadyThere => 'Schon in $_yourLibrary';
  @override
  String get addedPreparing => 'Hinzugefügt, wird vorbereitet';
  @override
  String get albumWhenReady => 'Kommt ins Album, sobald es bereit ist.';
  @override
  String get uploadedAlbumWhenReady =>
      'Hochgeladen. Kommt ins Album, sobald es bereit ist.';
  @override
  String get checking => 'Wird geprüft';
  @override
  String get checkingNote =>
      'Es wird geprüft, ob es schon in $_yourLibrary ist.';
  @override
  String percent(int done) => '$done %';
  @override
  String get adding => 'Wird hinzugefügt';
  @override
  String get addingNote =>
      _say('Kommt in deine Mediathek.', 'Kommt in Ihre Mediathek.');
  @override
  String get ready => 'Bereit zum Hinzufügen.';
  @override
  String get notFound => 'Nicht gefunden';
  @override
  String get notFoundNote =>
      'Nicht in $_yourLibrary gefunden. Vielleicht wird es noch verarbeitet, ist ausgeblendet oder liegt im Papierkorb.';
  @override
  String nothingUploaded({bool? inAlbum}) =>
      'Ausgelassen; nichts wurde hochgeladen.${switch (inAlbum) {
        true => ' Es ist im Album.',
        false => ' Nicht ins Album aufgenommen.',
        null => '',
      }}';
  @override
  String get addedToLibrary =>
      _say('Zu deiner Mediathek hinzugefügt', 'Zu Ihrer Mediathek hinzugefügt');
  @override
  String get notInAlbum => 'Nicht ins Album aufgenommen.';
  @override
  String get added => 'Hinzugefügt';
  @override
  String inLibrary({required bool album}) =>
      album ? 'In $_yourLibrary und im Album.' : 'In $_yourLibrary.';

  @override
  String reason(String key) => switch (key) {
    'offline' || 'network' => waitingForConnection,
    'waiting_for_wifi' => 'Wartet auf WLAN.',
    'roaming' ||
    'no_conditions' ||
    'conditions_unavailable' => 'Wartet auf eine erlaubte Verbindung.',
    'account_mismatch' ||
    'household_mismatch' => 'Wartet auf das Konto, für das geteilt wurde.',
    'cancelled' => 'Diese Übertragung wurde abgebrochen.',
    'batch_unknown' =>
      'Diese Übertragung steht nicht mehr unter Geteilte Fotos.',
    'timed_out' =>
      'Stube hat zu lange gebraucht. Es wird bald noch einmal versucht.',
    'server_busy' || 'busy' || 'rate_limited' =>
      'Stube ist ausgelastet. Es wird bald noch einmal versucht.',
    'resuming' => 'Das Hochladen geht dort weiter, wo es aufgehört hat.',
    'unavailable' => 'Stube war nicht zu erreichen.',
    'auth_retry' => 'Die Anmeldung wird noch einmal geprüft.',
    'insufficient_storage' => _say(
      'In Stube ist nicht genug Platz. Schaffe Platz und versuche es dann noch einmal.',
      'In Stube ist nicht genug Platz. Schaffen Sie Platz und versuchen Sie es dann noch einmal.',
    ),
    'insufficient_storage:account' => _say(
      'Dein Speicher in Stube ist voll. Gib Speicher frei und versuche es dann noch einmal.',
      'Ihr Speicher in Stube ist voll. Geben Sie Speicher frei und versuchen Sie es dann noch einmal.',
    ),
    'insufficient_storage:household' => _say(
      'Der Speicher eures Haushalts in Stube ist voll. Bitte die Leute in deinem Haushalt, Platz zu schaffen, und versuche es dann noch einmal.',
      'Der Speicher Ihres Haushalts in Stube ist voll. Bitten Sie die Personen in Ihrem Haushalt, Platz zu schaffen, und versuchen Sie es dann noch einmal.',
    ),
    'insufficient_storage:instance' => _say(
      'Der Stube-Server ist voll. Bitte die Person, die dein Stube betreibt, Platz zu schaffen, und versuche es dann noch einmal.',
      'Der Stube-Server ist voll. Bitten Sie die Person, die Ihr Stube betreibt, Platz zu schaffen, und versuchen Sie es dann noch einmal.',
    ),
    'sign_in_required' || 'access' => _say(
      'Melde dich wieder an, dann geht es weiter.',
      'Melden Sie sich wieder an, dann geht es weiter.',
    ),
    'transport_security' => 'Die Verbindung zu Stube ist nicht sicher.',
    'unconfirmed' => 'Stube hat das Ergebnis nicht bestätigt.',
    'unfinished' =>
      'Das wurde nicht fertig. Noch einmal versuchen oder verwerfen?',
    'unreadable' => 'Eine Datei konnte nicht gelesen werden.',
    'content_changed' =>
      'Eine Datei hat sich geändert, während sie hinzugefügt wurde.',
    'too_large' => 'Eine Datei ist größer, als Stube annimmt.',
    'folder_shared' => 'Der Ordner für Geteiltes ist für andere freigegeben.',
    'folder_unverified' =>
      'Der Ordner für Geteiltes konnte nicht geprüft werden.',
    'folder_unknown' => 'Der Ordner für Geteiltes konnte noch nicht geprüft werden. Es wird noch einmal versucht.',
    'landing_folder' => 'Der Ordner für Geteiltes hat sich geändert.',
    'name_conflict' => 'Eine Datei mit diesem Namen ist schon da.',
    'existing_unreadable' =>
      'Eine Datei, die schon da ist, konnte nicht gelesen werden.',
    'blob_missing' => _say(
      'Bei Stube ging etwas Hochgeladenes verloren. Versuche es noch einmal, dann wird es wieder gesendet.',
      'Bei Stube ging etwas Hochgeladenes verloren. Versuchen Sie es noch einmal, dann wird es wieder gesendet.',
    ),
    'motion_first' =>
      'Zuerst muss der Videoteil eines Fotos hinzugefügt werden.',
    'discarded' => _say('Du hast es verworfen.', 'Sie haben es verworfen.'),
    'superseded' => 'Etwas später Geteiltes ist an seine Stelle getreten.',
    'waiting_asset' ||
    'not_added_to_album' ||
    'adding_to_album' ||
    'asset_parked' =>
      'Die Dateien sind hochgeladen; der Schritt ins Album steht noch aus.',
    'asset_unknown' => 'Die Mediathek kennt diese Dateien noch nicht.',
    'album_changed' => _say(
      'Das Album hat sich geändert, seit du es gewählt hast, oder nimmt nichts an.',
      'Das Album hat sich geändert, seit Sie es gewählt haben, oder nimmt nichts an.',
    ),
    'audience_unconfirmed' => _say(
      'Bestätige, wer das Album sehen kann.',
      'Bestätigen Sie, wer das Album sehen kann.',
    ),
    'audience_changed' =>
      'Wer das Album sehen kann, hat sich vielleicht geändert.',
    'album_refused' => 'Das Album hat die Dateien nicht angenommen.',
    'album_full' => 'Das Album ist voll.',
    'interrupted' => 'Es hat aufgehört, bevor es fertig war.',
    'waiting' => 'Wartet darauf, dass es weitergeht.',
    'held' => _say(
      'Wartet auf deine Entscheidung.',
      'Wartet auf Ihre Entscheidung.',
    ),
    'internal' => 'In der App ist etwas schiefgegangen.',
    'not_running' => 'Läuft gerade nicht.',
    _ => resumeToTryAgain,
  };
  @override
  String get resumeToTryAgain => _say(
    'Setze es fort, um es noch einmal zu versuchen.',
    'Setzen Sie es fort, um es noch einmal zu versuchen.',
  );
  @override
  String get waitingToTryAgain => 'Wartet auf den nächsten Versuch.';

  @override
  String get trayLabel => 'Laufende Übertragungen';
  @override
  String get trayHint => 'Öffnet Geteilte Fotos';
  @override
  String trayNeedsYou(int shares) => shares > 1
      ? _say(
          '$shares Übertragungen brauchen dich',
          '$shares Übertragungen brauchen Sie',
        )
      : _say('Eine Übertragung braucht dich', 'Eine Übertragung braucht Sie');
  @override
  String trayUploading(int shares) => shares > 1
      ? '$shares Übertragungen werden hochgeladen'
      : 'Wird hochgeladen';
  @override
  String trayPaused(int shares) =>
      shares > 1 ? '$shares Übertragungen angehalten' : 'Angehalten';
  @override
  String trayTap(String why) =>
      '$why ${_say('Tippe', 'Tippen Sie')}, um Geteilte Fotos zu öffnen.';

  @override
  String get removeUnfinishedTitle => 'Unfertige Importe entfernen?';
  @override
  String removeUnfinishedNote(String device) {
    final dem = device.startsWith('i') ? device : 'Gerät';
    return 'Stube Photos weiß nicht, ob beim Abmelden dieses Kontos alles '
        'aufgeräumt wurde, was für das Konto geteilt war. Deshalb behält die App '
        'diese Kopien und fügt nichts Neues hinzu. Beim Entfernen werden die '
        'unfertigen Kopien gelöscht, die Stube Photos auf diesem $dem für dieses '
        'Konto hat. Was noch nicht hinzugefügt war, geht verloren und '
        '${_say('du müsstest', 'Sie müssten')} es noch einmal teilen. Die '
        'Originale auf dem $dem bleiben unberührt, und Fotos, die schon in '
        '$_yourLibrary sind, bleiben dort.';
  }

  @override
  String get remove => 'Entfernen';
  @override
  String removal(ImportRecoveryOutcome outcome) => switch (outcome) {
    ImportRecoveryOutcome.cleared => 'Unfertige Importe entfernt.',
    ImportRecoveryOutcome.notNeeded => 'Es gab nichts zu entfernen.',
    ImportRecoveryOutcome.inUse => _say(
      'Stube Photos ist mit diesem Konto beschäftigt, deshalb wurde nichts entfernt. Versuche es gleich noch einmal.',
      'Stube Photos ist mit diesem Konto beschäftigt, deshalb wurde nichts entfernt. Versuchen Sie es gleich noch einmal.',
    ),
    ImportRecoveryOutcome.cannotCheck => _say(
      'Stube Photos konnte dieses Konto nicht prüfen, deshalb wurde nichts entfernt. Versuche es später noch einmal.',
      'Stube Photos konnte dieses Konto nicht prüfen, deshalb wurde nichts entfernt. Versuchen Sie es später noch einmal.',
    ),
    ImportRecoveryOutcome.changed => 'Bei diesem Konto hat sich etwas geändert, deshalb wurde nichts entfernt.',
    ImportRecoveryOutcome.failed => _say(
      'Manche unfertigen Importe konnten noch nicht entfernt werden. Versuche es später noch einmal.',
      'Manche unfertigen Importe konnten noch nicht entfernt werden. Versuchen Sie es später noch einmal.',
    ),
  };
}
