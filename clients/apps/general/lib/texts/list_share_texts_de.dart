import 'list_share_texts.dart';

/// German, with "Sie" when [formal].
class GermanListShareTexts extends ListShareTexts {
  /// Creates the texts.
  const GermanListShareTexts({this.formal = false});

  /// Whether the person is addressed with "Sie".
  final bool formal;

  String get _you => formal ? 'Sie' : 'du';

  @override
  String get share => 'Teilen';
  @override
  String title(String list) => '„$list“ teilen';
  @override
  String get intro =>
      '„Ansehen“ heißt, die Aufgaben zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Nur $_you ${formal ? 'können' : 'kannst'} die Liste teilen, umbenennen oder löschen.';
  @override
  String get whoSees => 'Geteilt mit';
  @override
  String get nobody => 'Noch niemand';
  @override
  String get shareWith => 'Teilen mit';
  @override
  String get everyone => 'Alle im Haushalt';
  @override
  String get everyoneMeaning =>
      'Auch wer später dazukommt. Gäste sehen sie nicht.';
  @override
  String get someone => 'Jemand';
  @override
  String role({required bool change}) => change ? 'Ändern' : 'Ansehen';
  @override
  String get stop => 'Nicht mehr teilen';
  @override
  String gains(
    String? who,
    String list,
    int? tasks, {
    required bool change,
    required bool raised,
  }) {
    final subject = who ?? 'Alle im Haushalt außer Gästen';
    final can = who == null ? 'können' : 'kann';
    final what = raised
        ? 'ändern'
        : change
        ? 'sehen und ändern'
        : 'sehen';
    final later = who == null
        ? ' Das gilt auch für alle, die später dazukommen.'
        : '';
    if (tasks == 0) {
      return '„$list“ hat noch keine Aufgaben. $subject $can dann $what, was dazukommt.$later';
    }
    final all = switch (tasks) {
      null => 'alle Aufgaben',
      1 => 'die eine Aufgabe',
      final n => 'alle $n Aufgaben',
    };
    return '$subject $can dann $all in „$list“ $what.$later';
  }

  @override
  String get give => 'Zugriff geben';
  @override
  String loses(String? who) =>
      '${who ?? 'Die anderen'} ${who == null ? 'sehen' : 'sieht'} die Liste dann nicht mehr. Kopien auf Handys verschwinden bei der nächsten Aktualisierung.';
  @override
  String keeps(String who, {required bool losesChanging}) =>
      '$who sieht die Liste weiter über „$everyone“${losesChanging ? ', kann sie aber nicht mehr ändern' : ''}.';
  @override
  String get namedKeep => 'Wer mit Namen ausgewählt ist, behält die Liste.';
  @override
  String shared(String? who) =>
      'Die Liste ist jetzt mit ${who ?? 'allen im Haushalt'} geteilt.';
  @override
  String stopped(String? who) =>
      'Die Liste ist nicht mehr mit ${who ?? 'allen im Haushalt'} geteilt.';
  @override
  String get notRead =>
      'Es konnte nicht geladen werden, wer diese Liste sieht.';
  @override
  String get notChanged =>
      'Der Server hat das nicht bestätigt. ${formal ? 'Prüfen Sie' : 'Prüfe'} die Liste.';
  @override
  String get changedMeanwhile =>
      'Das hat sich inzwischen geändert. ${formal ? 'Prüfen Sie es und wählen Sie' : 'Prüfe es und wähle'} noch einmal.';
  @override
  String get someLists => 'Mit einigen geteilt';
  @override
  String people(List<String> names, int others) {
    final all = [
      ...names,
      if (others > 0)
        others == 1 ? 'einer weiteren Person' : '$others weiteren Personen',
    ];
    if (all.length < 2) return all.firstOrNull ?? 'anderen';
    return '${all.take(all.length - 1).join(', ')} und ${all.last}';
  }

  @override
  String sharedWith(String? people) =>
      'Geteilt mit ${people ?? 'allen in diesem Haushalt außer Gästen'}.';
  @override
  String sharedBy(String? owner, {required bool change, required bool all}) =>
      '${owner ?? 'Jemand anderes'} teilt diese Liste mit ${all
          ? 'allen in diesem Haushalt außer Gästen'
          : formal
          ? 'Ihnen'
          : 'dir'}. ${formal ? 'Sie können' : 'Du kannst'} ${change ? 'die Aufgaben ändern' : 'sie nur ansehen'}.';
  @override
  String moveShows(String? people) =>
      'Sie ist dann mit ${people ?? 'allen in diesem Haushalt außer Gästen'} geteilt.';
  @override
  String get moveHidesForOthers => 'Für alle anderen verschwindet sie.';
  @override
  String get deleteForOthers =>
      'Die anderen sehen sie dann nicht mehr. Nach dem Wiederherstellen ${formal ? 'sehen nur Sie' : 'siehst nur du'} sie.';
  @override
  String get leave => 'Liste verlassen';
  @override
  String leaveQuestion(String list) => '„$list“ verlassen?';
  @override
  String leaveEffect(
    String? owner, {
    required bool keep,
    required bool ownerless,
  }) => keep
      ? 'Damit endet nur die Freigabe mit ${formal ? 'Ihrem' : 'deinem'} Namen. ${formal ? 'Sie sehen' : 'Du siehst'} die Liste weiter, weil der ganze Haushalt sie hat, ${formal ? 'können' : 'kannst'} sie aber vielleicht nicht mehr ändern.'
      : '${formal ? 'Sie sehen' : 'Du siehst'} die Liste und ihre Aufgaben dann nicht mehr, auch nicht auf dem Handy. ${ownerless ? 'Sie gehört niemandem mehr, der sie wieder mit ${formal ? 'Ihnen' : 'dir'} teilen könnte' : 'Nur ${owner ?? 'wer sie angelegt hat'} kann sie wieder mit ${formal ? 'Ihnen' : 'dir'} teilen'}.';
  @override
  String left(String list) => 'Die Liste „$list“ wurde verlassen.';
  @override
  String get notAllowed =>
      'Das ist nicht mehr erlaubt. Es wurde nichts geändert.';
  @override
  String ownerLeft({required bool change, required bool take}) =>
      'Diese Liste gehört niemandem mehr. ${formal ? 'Sie können' : 'Du kannst'} ${change ? 'die Aufgaben ändern' : 'sie nur ansehen'}${take ? ' oder sie übernehmen' : ''}.';
  @override
  String get takeOver => 'Liste übernehmen';
  @override
  String takeOverQuestion(String list) => '„$list“ übernehmen?';
  @override
  String takeOverEffect({required bool change}) =>
      'Diese Liste gehört niemandem mehr. Danach gehört sie ${formal ? 'Ihnen' : 'dir'}, und ${formal ? 'Sie können' : 'du kannst'} ${change ? '' : 'ihre Aufgaben ändern und '}sie teilen, umbenennen und löschen. Für alle anderen bleibt alles gleich.';
  @override
  String tookOver(String list) =>
      'Die Liste „$list“ gehört jetzt ${formal ? 'Ihnen' : 'dir'}.';
  @override
  String get hasOwner => 'Diese Liste gehört inzwischen jemandem.';
  @override
  String get cannotDoTask =>
      'Diese Person kann die Liste nicht ändern. ${formal ? 'Wählen Sie' : 'Wähle'} jemanden, der das kann.';
}
