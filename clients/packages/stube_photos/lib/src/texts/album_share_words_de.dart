import 'package:stube_core/stube_core.dart';

import '../album_sharing.dart' show AlbumRole;
import 'album_share_words.dart';
import 'album_words_de.dart';

/// German, with "du" or, when [formal], with "Sie".
class GermanAlbumShareWords extends AlbumShareWords {
  /// Creates the words.
  const GermanAlbumShareWords({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String _say(String informal, String polite) => formal ? polite : informal;

  /// Inside a sentence.
  static String _name(String? name) => name ?? 'alle im Haushalt';

  @override
  String title(String title) => '„$title“ teilen';
  @override
  String get everyone => 'Alle im Haushalt';
  @override
  String get everyoneMeaning =>
      'Auch Personen, die später dazukommen. Gäste können es nicht sehen.';
  @override
  String get someoneElse => 'Jemand anderes';
  @override
  String intro({required bool adding}) {
    final who = _say(
      'Personen, mit denen du teilst, können die Fotos und Videos ansehen',
      'Personen, mit denen Sie teilen, können die Fotos und Videos ansehen',
    );
    return adding
        ? '$who. Mit „${role(AlbumRole.add)}“ können sie auch eigene hinzufügen und diese wieder entfernen.'
        : '$who, aber keine hinzufügen, ändern oder entfernen.';
  }

  @override
  String role(AlbumRole role) => switch (role) {
    AlbumRole.view => 'Ansehen',
    AlbumRole.add => 'Ansehen und hinzufügen',
  };
  @override
  String roleMeaning(AlbumRole role) => switch (role) {
    AlbumRole.view => 'Die Fotos ansehen und speichern.',
    AlbumRole.add => 'Auch eigene Fotos hinzufügen und wieder entfernen.',
  };
  @override
  String access(String? name) => 'Zugriff für ${_name(name)}';
  @override
  String get whoSees => 'Wer es sehen kann';
  @override
  String get shareWith => 'Teilen mit';
  @override
  String get share => 'Teilen';
  @override
  String get remove => 'Entfernen';
  @override
  String get updating => 'Es wird aktualisiert, wer es sehen kann';
  @override
  String changing(String? name) => 'Zugriff für ${_name(name)} wird geändert';
  @override
  String get addsThroughEveryone =>
      'Kann über „$everyone“ ansehen und hinzufügen';
  @override
  String notShown(int? count) {
    final only = _say(
      'Andere sehen nur Fotos, die du bearbeiten kannst und nicht ausgeblendet hast.',
      'Andere sehen nur Fotos, die Sie bearbeiten können und nicht ausgeblendet haben.',
    );
    return switch (count) {
      null => '$only Deshalb fehlen ihnen vielleicht welche.',
      0 => 'Andere sehen alle Fotos in diesem Album.',
      1 => '1 Foto ist für andere nicht zu sehen. $only',
      _ => '$count Fotos sind für andere nicht zu sehen. $only',
    };
  }

  @override
  String get backupMayFill =>
      'Wenn die Sicherung eines Handys oder Tablets dieses Album füllt, werden auch neue Fotos und Videos hinzugefügt und geteilt, mit ihrem Aufnahmeort.';
  @override
  String get backupFills =>
      'Die Sicherung fügt neue Fotos und Videos aus einem Album auf ${_say('deinem', 'Ihrem')} Handy oder Tablet zu diesem Album hinzu. Alle, mit denen es geteilt ist, sehen sie, auch ihren Aufnahmeort.';
  @override
  String get checkingBackup =>
      'Es wird geprüft, ob die Sicherung Fotos und Videos zu diesem Album hinzufügt …';
  @override
  String get backupUnknown =>
      'Es ließ sich nicht prüfen, ob die Sicherung Fotos und Videos zu diesem Album hinzufügt. '
      '${_say('Prüfe es noch einmal, bevor du das Album mit weiteren Personen teilst.', 'Prüfen Sie es noch einmal, bevor Sie das Album mit weiteren Personen teilen.')}';
  @override
  String get checkBackupAgain => 'Sicherung noch einmal prüfen';

  @override
  String stopQuestion(String? name) => 'Nicht mehr mit ${_with(name)} teilen?';
  static String _with(String? name) => name ?? 'allen im Haushalt';
  @override
  String get stop => 'Nicht mehr teilen';
  @override
  String keepsThroughEveryone({required bool losesAdding}) =>
      'Das Album bleibt über „$everyone“ sichtbar.'
      '${losesAdding ? ' Fotos hinzufügen geht dann nicht mehr.' : ''}';
  @override
  String get namedKeep =>
      '${_say('Personen, die du einzeln ausgewählt hast,', 'Personen, die Sie einzeln ausgewählt haben,')} '
      'behalten das Album. Die anderen verlieren es, und was sie hinzugefügt haben, ist nicht mehr zu sehen. '
      'Schon gespeicherte Kopien bleiben ihnen.';
  @override
  String get accessEnds =>
      'Wer keinen Zugriff mehr hat, sieht das Album nicht mehr. Fotos, die diese Personen hinzugefügt haben, sehen auch die anderen nicht mehr. '
      'Schon gespeicherte Kopien bleiben ihnen.';

  @override
  String canSee(String? name, {required bool add}) =>
      '${name ?? everyone} ${name == null ? 'können' : 'kann'} dieses Album jetzt sehen'
      '${add ? ' und Fotos hinzufügen' : ''}.';
  @override
  String stillSees(String? name) =>
      '${name ?? everyone} ${name == null ? 'können' : 'kann'} dieses Album weiterhin über „$everyone“ sehen.';
  @override
  String noLongerShared(String? name) =>
      'Das Album ist nicht mehr mit ${_with(name)} geteilt.';
  @override
  String roleSet(String? name, AlbumRole role) =>
      'Für ${_name(name)} gilt jetzt „${this.role(role)}“.';
  @override
  String removedMeanwhile(String? name) =>
      'Der Zugriff für ${_name(name)} wurde inzwischen beendet und deshalb nicht geändert.';
  @override
  String changedMeanwhile(String? name) =>
      'Der Zugriff für ${_name(name)} wurde inzwischen geändert. '
      '${_say('Prüfe ihn und wähle noch einmal.', 'Prüfen Sie ihn und wählen Sie noch einmal.')}';
  @override
  String get notRead =>
      'Es ließ sich nicht prüfen, wer dieses Album sehen kann.';
  @override
  String get notShared => 'Das Album konnte nicht geteilt werden.';
  @override
  String get notRemoved => 'Der Zugriff konnte nicht beendet werden.';
  @override
  String notChanged(String? name) =>
      'Der Zugriff für ${_name(name)} konnte nicht geändert werden.';
  @override
  String failure(
    StubeProblem? problem,
    String otherwise,
  ) => GermanAlbumWords(formal: formal).failure(
    problem,
    '$otherwise ${_say('Versuche es noch einmal.', 'Versuchen Sie es noch einmal.')}',
  );
}
