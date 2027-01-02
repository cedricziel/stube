import 'tasks_texts.dart';

/// German with "du".
class GermanTasksTexts extends TasksTexts {
  /// Creates the texts.
  const GermanTasksTexts();

  @override
  String get unavailable => 'Aufgaben nicht verfügbar';
  @override
  String get unavailableMeaning =>
      'Prüfe deinen Zugriff im Haushalt oder melde dich neu an.';
  @override
  String get tryAgain => 'Noch einmal versuchen';
  @override
  String get loading => 'Aufgaben werden geladen …';
  @override
  String get updating => 'Aufgaben werden aktualisiert';
  @override
  String get notRefreshed => 'Die Aufgaben konnten nicht geladen werden.';
  @override
  String get stale =>
      'Das Neuladen hat nicht geklappt. Diese Aufgaben sind vielleicht veraltet.';
  @override
  String get refresh => 'Neu laden';
  @override
  String get retry => 'Noch einmal versuchen';
  @override
  String get cancel => 'Abbrechen';
  @override
  String get save => 'Speichern';
  @override
  String get delete => 'Löschen';
  @override
  String get listGone => 'Diese Liste wurde entfernt.';
  @override
  String get listAlreadyGone => 'Diese Liste wurde schon entfernt.';
  @override
  String get taskGone => 'Diese Aufgabe wurde schon entfernt.';
  @override
  String get taskOrListGone => 'Diese Aufgabe oder Liste wurde entfernt.';
  @override
  String get retryFirst =>
      'Versuche zuerst die unbestätigte Änderung noch einmal.';
  @override
  String get retryExpired =>
      'Für einen neuen Versuch ist es zu spät. Prüfe die Liste, bevor du es noch einmal versuchst.';
  @override
  String get unconfirmed => 'Die Änderung wurde nicht bestätigt.';
  @override
  String get listNotEmpty =>
      'Diese Liste hat noch Aufgaben. Lösche die Aufgaben und versuche es dann noch einmal.';
  @override
  String get checkDetails => 'Prüfe die Angaben und versuche es noch einmal.';
  @override
  String nameRefused(String reason) =>
      'Der Server nimmt diesen Namen nicht an. Wähle einen anderen.';
  @override
  String get tooManyLists =>
      'Du hast 20 eigene Listen. Mehr kann eine Person nicht haben. Eine gelöschte zählt noch 30 Tage.';
  @override
  String taskChanged(String now) =>
      'Jemand anderes hat diese Aufgabe geändert. Sie ist jetzt $now.';
  @override
  String listRenamed(String name) =>
      'Jemand anderes hat diese Liste geändert. Sie heißt jetzt „$name“.';
  @override
  String get listChanged =>
      'Die Liste hat sich geändert. Sieh sie dir noch einmal an.';
  @override
  String describeTask(String name, {required bool done}) =>
      '„$name“${done ? ', erledigt' : ''}';
  @override
  String describeWeekly(String name, String? who, String date) =>
      '„$name“, ${who == null ? '' : '$who, '}${day(date)}';
  @override
  String get unassigned => 'Niemand';
  @override
  String get assignedTo => 'Wer sie erledigt';
  @override
  String enterTask({required bool weekly, required bool who}) => !weekly
      ? 'Gib eine Aufgabe ein.'
      : who
      ? 'Gib eine Aufgabe, ein Datum und eine Person ein.'
      : 'Gib eine Aufgabe und ein Datum ein.';
  @override
  String get enterListName => 'Gib einen Namen mit 1 bis 80 Zeichen ein.';
  @override
  String check({required bool done}) => done ? 'Wieder öffnen' : 'Erledigen';
  @override
  String complete({required bool takeOver}) =>
      takeOver ? 'Übernehmen und erledigen' : 'Erledigen';
  @override
  String completeNamed(String name, {required bool takeOver}) =>
      '$name ${takeOver ? 'übernehmen und erledigen' : 'erledigen'}';
  @override
  String get takes => 'Wer sie erledigt, übernimmt sie.';
  @override
  String tickRefused(String name, String why) => '„$name“: $why';
  @override
  String tickLost(String name, int waiting) => [
    'Die Änderung an „$name“ wurde nicht bestätigt.',
    if (waiting == 1) '1 weitere Änderung wartet.',
    if (waiting > 1) '$waiting weitere Änderungen warten.',
  ].join(' ');
  @override
  String editList({required bool renameOnly}) =>
      renameOnly ? 'Umbenennen' : 'Liste bearbeiten';
  @override
  String actionsFor(String name) => 'Aktionen für $name';
  @override
  String edit([String? name]) =>
      name == null ? 'Bearbeiten' : '$name bearbeiten';
  @override
  String get moveTo => 'Verschieben …';
  @override
  String get deleteList => 'Liste löschen';
  @override
  String deletedTask(String name) => '„$name“ wurde gelöscht.';
  @override
  String get undoDelete => 'Löschen rückgängig machen';
  @override
  String get saveBeforeMove =>
      'Speichere deine Änderungen, bevor du die Aufgabe verschiebst.';
  @override
  String get onlyYou => 'Nur du';
  @override
  String get household => 'Haushalt';
  @override
  String get sharedLists => 'Mit dem Haushalt geteilt';
  @override
  String moveQuestion(String name, String list) =>
      '„$name“ in die Liste „$list“ verschieben?';
  @override
  String moveConfirm(String list) => 'In „$list“ verschieben';
  @override
  String get moveHides =>
      'Dann siehst nur du sie. Für die anderen verschwindet sie.';
  @override
  String get moveShows =>
      'Dann können alle in diesem Haushalt außer Gästen sie sehen und ändern.';
  @override
  String get moveNotes =>
      'Was du auf dem Handy ergänzt hast, zum Beispiel Notizen, geht mit.';
  @override
  String get editOnPhone =>
      'Name und Datum in der Erinnerungs- oder Kalender-App ändern.';
  @override
  String onPhone({required bool done}) => done
      ? 'In der Erinnerungs- oder Kalender-App wieder öffnen.'
      : 'In der Erinnerungs- oder Kalender-App abhaken.';
  @override
  String get becomesYours => 'Sie wird deine Aufgabe.';
  @override
  String moved(String name, String list) =>
      '„$name“ wurde in „$list“ verschoben.';
  @override
  String get nothingToClear => 'Es war nichts mehr zu löschen.';
  @override
  String cleared(int n) => n == 1
      ? '1 erledigte Aufgabe wurde gelöscht.'
      : '$n erledigte Aufgaben wurden gelöscht.';
  @override
  String get undoClear => 'Löschen rückgängig machen';
  @override
  String get undoGone => 'Das lässt sich nicht mehr rückgängig machen.';
  @override
  String deleteListQuestion(String name) => '„$name“ löschen?';
  @override
  String deleteListEffect(int tasks) =>
      '${tasks == 0 ? 'Die Liste wird gelöscht. Sie hat keine Aufgaben.' : 'Die Liste wird mit ${tasks == 1 ? 'ihrer Aufgabe' : 'ihren $tasks Aufgaben'} gelöscht.'} Du kannst sie 30 Tage lang unter „Gelöschte Listen“ wiederherstellen.';
  @override
  String count(int tasks) => tasks == 1 ? '1 Aufgabe' : '$tasks Aufgaben';
  @override
  String get deletedLists => 'Gelöschte Listen';
  @override
  String restorable(int tasks, String until) =>
      '${count(tasks)} · wird am $until gelöscht';
  @override
  String restore([String? name]) =>
      name == null ? 'Wiederherstellen' : '$name wiederherstellen';
  @override
  String notRestorable(String name) =>
      '„$name“ kann nicht mehr wiederhergestellt werden.';
  @override
  String restored(String name) => 'Die Liste „$name“ wurde wiederhergestellt.';
  @override
  String get recentlyDeleted => 'Zuletzt gelöscht';
  @override
  String completedTasks(int n) => '$n erledigte Aufgaben';
  @override
  String recentUntil(List<String> names, int count, String until) =>
      names.isEmpty
      ? 'Wiederherstellbar bis $until'
      : '${names.join(', ')}${count > names.length ? ' und ${count - names.length} weitere' : ''}, bis $until';
  @override
  String get nothingDeleted =>
      'In den letzten 30 Tagen wurde nichts aus dieser Liste gelöscht.';
  @override
  String recentRestored(String name) => '„$name“ wurde wiederhergestellt.';
  @override
  String get recentNotLoaded =>
      'Die gelöschten Aufgaben konnten nicht geladen werden. Versuche es noch einmal.';
  @override
  String get connectPhone => 'Handy verbinden';
  @override
  String get connectUnknown =>
      'Dieser Server braucht ein Update, um ein Handy mit den Aufgaben zu verbinden.';
  @override
  String get recentUnknown =>
      'Dieser Server braucht ein Update, um gelöschte Aufgaben zu zeigen.';
  @override
  String listDeleted(String name, {required bool restorable}) =>
      'Die Liste „$name“ wurde gelöscht.${restorable ? ' Du kannst sie unter „Gelöschte Listen“ wiederherstellen.' : ''}';
  @override
  String get nothingAdded =>
      'Es wurde nichts hinzugefügt. Die Liste wurde entfernt, oder dieser Server braucht ein Update.';
  @override
  String audience({required bool onlyYou}) => onlyYou
      ? 'Nur du kannst die Aufgaben in dieser Liste sehen und bearbeiten.'
      : 'Alle in diesem Haushalt außer Gästen können diese Liste sehen und bearbeiten.';
  @override
  String get whoSeesIt => 'Wer sie sieht';
  @override
  String get everyone => 'Alle in deinem Haushalt';
  @override
  String get everyoneMeaning =>
      'Außer Gästen. Alle anderen können auch die Aufgaben und die Liste ändern.';
  @override
  String get name => 'Name';
  @override
  String get listNameLabel => 'Name der Liste';
  @override
  String dueDate(String? date, {required bool first}) => date == null
      ? (first ? 'Ersten Termin wählen' : 'Termin wählen')
      : '${first ? 'Erster Termin' : 'Termin'}: $date';
  @override
  String get newList => 'Neue Liste';
  @override
  String get create => 'Erstellen';
  @override
  String task({required bool many}) =>
      many ? 'Aufgaben, eine pro Zeile' : 'Aufgabe';
  @override
  String get repeatWeekly => 'Jede Woche wiederholen';
  @override
  String add([int? tasks]) =>
      tasks == null ? 'Hinzufügen' : '${count(tasks)} hinzufügen';
  @override
  String tooManyTasks(int tasks) =>
      'Höchstens 100 Aufgaben auf einmal. Das sind $tasks.';
  @override
  String taskTooLong(int line, String start) =>
      'Aufgabe $line hat mehr als 200 Zeichen: „$start…“';
  @override
  String get completed => 'Erledigt';
  @override
  String get clearCompleted => 'Erledigte löschen';
  @override
  String listName(String name, {required bool private, String? first}) {
    if (private && name == 'Private') return 'Privat';
    if (first == 'shopping' && name == 'Shopping') return 'Einkaufen';
    if (first == 'chores' && name == 'Chores') return 'Hausarbeit';
    return name;
  }

  @override
  String day(String date) => date.split('-').reversed.join('.');
  @override
  String get weekly => 'Jede Woche';
  @override
  String overdue(String date) => 'Überfällig · $date';
  @override
  String get today => 'Heute';
  @override
  String get tomorrow => 'Morgen';
}

/// German with "Sie": only the texts that differ.
class FormalGermanTasksTexts extends GermanTasksTexts {
  /// Creates the texts.
  const FormalGermanTasksTexts();

  @override
  String get unavailableMeaning =>
      'Prüfen Sie Ihren Zugriff im Haushalt oder melden Sie sich neu an.';
  @override
  String get retryFirst =>
      'Versuchen Sie zuerst die unbestätigte Änderung noch einmal.';
  @override
  String get retryExpired =>
      'Für einen neuen Versuch ist es zu spät. Prüfen Sie die Liste, bevor Sie es noch einmal versuchen.';
  @override
  String get listNotEmpty =>
      'Diese Liste hat noch Aufgaben. Löschen Sie die Aufgaben und versuchen Sie es dann noch einmal.';
  @override
  String get checkDetails =>
      'Prüfen Sie die Angaben und versuchen Sie es noch einmal.';
  @override
  String nameRefused(String reason) =>
      'Der Server nimmt diesen Namen nicht an. Wählen Sie einen anderen.';
  @override
  String get tooManyLists =>
      'Sie haben 20 eigene Listen. Mehr kann eine Person nicht haben. Eine gelöschte zählt noch 30 Tage.';
  @override
  String get listChanged =>
      'Die Liste hat sich geändert. Sehen Sie sie sich noch einmal an.';
  @override
  String enterTask({required bool weekly, required bool who}) => !weekly
      ? 'Geben Sie eine Aufgabe ein.'
      : who
      ? 'Geben Sie eine Aufgabe, ein Datum und eine Person ein.'
      : 'Geben Sie eine Aufgabe und ein Datum ein.';
  @override
  String get enterListName => 'Geben Sie einen Namen mit 1 bis 80 Zeichen ein.';
  @override
  String get saveBeforeMove =>
      'Speichern Sie Ihre Änderungen, bevor Sie die Aufgabe verschieben.';
  @override
  String get onlyYou => 'Nur Sie';
  @override
  String get moveHides =>
      'Dann sehen nur Sie sie. Für die anderen verschwindet sie.';
  @override
  String get moveNotes =>
      'Was Sie auf dem Handy ergänzt haben, zum Beispiel Notizen, geht mit.';
  @override
  String get becomesYours => 'Sie wird Ihre Aufgabe.';
  @override
  String deleteListEffect(int tasks) =>
      '${tasks == 0 ? 'Die Liste wird gelöscht. Sie hat keine Aufgaben.' : 'Die Liste wird mit ${tasks == 1 ? 'ihrer Aufgabe' : 'ihren $tasks Aufgaben'} gelöscht.'} Sie können sie 30 Tage lang unter „Gelöschte Listen“ wiederherstellen.';
  @override
  String get recentNotLoaded =>
      'Die gelöschten Aufgaben konnten nicht geladen werden. Versuchen Sie es noch einmal.';
  @override
  String listDeleted(String name, {required bool restorable}) =>
      'Die Liste „$name“ wurde gelöscht.${restorable ? ' Sie können sie unter „Gelöschte Listen“ wiederherstellen.' : ''}';
  @override
  String audience({required bool onlyYou}) => onlyYou
      ? 'Nur Sie können die Aufgaben in dieser Liste sehen und bearbeiten.'
      : 'Alle in diesem Haushalt außer Gästen können diese Liste sehen und bearbeiten.';
  @override
  String get everyone => 'Alle in Ihrem Haushalt';
}
