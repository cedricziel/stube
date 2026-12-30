part of 'tables.dart';

/// English and German words for the native Tables module.
class _TablesCopy {
  const _TablesCopy(this.german);

  factory _TablesCopy.of(String locale) =>
      _TablesCopy(locale.toLowerCase().startsWith('de'));

  final bool german;

  String get tables => german ? 'Tabellen' : 'Tables';
  String get refresh => german ? 'Aktualisieren' : 'Refresh';
  String get newTable => german ? 'Neue Tabelle' : 'New table';
  String get loadingTables =>
      german ? 'Tabellen werden geladen' : 'Loading tables';
  String get loadingTable => german ? 'Tabelle wird geladen' : 'Loading table';
  String get loadingRows => german ? 'Zeilen werden geladen' : 'Loading rows';
  String get loadingMore =>
      german ? 'Weitere Zeilen werden geladen' : 'Loading more rows';
  String get noTablesTitle => german ? 'Noch keine Tabellen' : 'No tables yet';
  String get noTablesDescription => german
      ? 'Erstelle eine private Tabelle für das Inventar deines Haushalts.'
      : 'Create a private table for your household inventory.';
  String get tableName => german ? 'Tabellenname' : 'Table name';
  String get createTable => german ? 'Tabelle erstellen' : 'Create table';
  String get onlyYouSee => german
      ? 'Du allein siehst eine Tabelle, bis du sie teilst.'
      : 'Only you see a table until you share it.';
  String get cancel => german ? 'Abbrechen' : 'Cancel';
  String get close => german ? 'Schließen' : 'Close';
  String get save => german ? 'Speichern' : 'Save';
  String get add => german ? 'Hinzufügen' : 'Add';
  String get addRow => german ? 'Zeile hinzufügen' : 'Add row';
  String get newRow => german ? 'Neue Zeile' : 'New row';
  String get rowDetails => german ? 'Zeilendetails' : 'Row details';
  String get newRowDescription => german
      ? 'Fülle die Werte für die neue Zeile aus.'
      : 'Fill in the values for the new row.';
  String get editRowDescription => german
      ? 'Bearbeite die Werte und speichere sie dann.'
      : 'Edit the values, then save.';
  String get readOnlyRowDescription => german
      ? 'Du kannst diese Zeile sehen, aber nicht ändern.'
      : 'You can see this row, but not change it.';
  String get deleteRow => german ? 'Zeile löschen' : 'Delete row';
  String get confirmDeleteRow => german
      ? 'Diese Zeile löschen? Das lässt sich nicht rückgängig machen.'
      : 'Delete this row? This cannot be undone.';
  String get keepRow => german ? 'Zeile behalten' : 'Keep row';
  String get confirmDelete => german ? 'Löschen' : 'Delete';
  String get reloadLatest => german ? 'Neueste laden' : 'Reload latest';
  String get allTables => german ? 'Alle Tabellen' : 'All tables';
  String get renameTable => german ? 'Tabelle umbenennen' : 'Rename table';
  String get columns => german ? 'Spalten' : 'Columns';
  String get addColumn => german ? 'Spalte hinzufügen' : 'Add column';
  String get columnName => german ? 'Spaltenname' : 'Column name';
  String get rename => german ? 'Umbenennen' : 'Rename';
  String get renameColumn => german ? 'Spalte umbenennen' : 'Rename column';
  String get renameTableDescription => german
      ? 'Nur der Name ändert sich. Die Zeilen bleiben wie sie sind.'
      : 'Only the name changes. The rows stay as they are.';
  String get addColumnDescription => german
      ? 'Bestehende Zeilen lassen die neue Spalte leer. Der Typ lässt sich später nicht ändern.'
      : 'Existing rows leave the new column blank. Its type cannot be changed later.';
  String get renameColumnDescription => german
      ? 'Bestehende Werte bleiben bei dieser Spalte.'
      : 'Existing values stay with this column.';
  String get addColumnsFirst => german
      ? 'Füge Spalten hinzu, bevor du Zeilen einträgst.'
      : 'Add columns before entering rows.';
  String get type => german ? 'Typ' : 'Type';
  String get kindText => german ? 'Text' : 'Text';
  String get kindDecimal => german ? 'Dezimalzahl' : 'Decimal';
  String get kindDate => german ? 'Datum' : 'Date';
  String get kindBoolean => german ? 'Wahr/Falsch' : 'Boolean';
  String get filter => german ? 'Filtern' : 'Filter';
  String get sort => german ? 'Sortieren' : 'Sort';
  String get apply => german ? 'Anwenden' : 'Apply';
  String get clearFilter => german ? 'Filter löschen' : 'Clear filter';
  String get defaultOrder => german ? 'Standardreihenfolge' : 'Default order';
  String get ascending => german ? 'Aufsteigend' : 'Ascending';
  String get descending => german ? 'Absteigend' : 'Descending';
  String get filterValue => german ? 'Wert' : 'Value';
  String get enterBooleanFilter =>
      german ? 'Gib true oder false ein.' : 'Enter true or false.';
  String get noRowsTitle => german ? 'Noch keine Zeilen' : 'No rows yet';
  String get noRowsWriter => german
      ? 'Füge eine Zeile hinzu, um diese Tabelle zu beginnen.'
      : 'Add a row to start this table.';
  String get noRowsReader =>
      german ? 'Diese Tabelle hat keine Zeilen.' : 'This table has no rows.';
  String get changedRow => german
      ? 'Jemand anderes hat diese Zeile geändert. Lade die neueste Version, um sie zu prüfen; deine Änderungen sind noch da.'
      : 'Someone else changed this row. Reload the latest version to review it; your changes are still here.';
  String get changedTable => german
      ? 'Jemand anderes hat diese Tabelle geändert. Lade die neueste Version, um deine Änderung zu prüfen; sie ist noch da.'
      : 'Someone else changed this table. Reload the latest version to review your change; it is still here.';
  String get enterTableName =>
      german ? 'Gib einen Tabellennamen ein.' : 'Enter a table name.';
  String get enterColumnName =>
      german ? 'Gib einen Spaltennamen ein.' : 'Enter a column name.';
  String get couldNotLoadTable => german
      ? 'Die Tabelle konnte nicht geladen werden.'
      : 'Could not load the table.';
  String get couldNotLoadRows =>
      german ? 'Zeilen konnten nicht geladen werden.' : 'Could not load rows';
  String get couldNotLoadMore => german
      ? 'Weitere Zeilen konnten nicht geladen werden.'
      : 'Could not load more rows';
  String get rowsMoreFailed => german
      ? 'Der Rest der Zeilen konnte nicht geladen werden.'
      : 'The rest of the rows could not be loaded.';
  String get couldNotSave => german
      ? 'Speichern nicht möglich. Prüfe deine Verbindung und versuche es noch einmal.'
      : 'Could not save. Check your connection and try again.';
  String get retryExpired => german
      ? 'Für einen neuen Versuch ist es zu spät. Prüfe, ob es schon gespeichert wurde, bevor du es noch einmal versuchst.'
      : 'Retry expired. Check whether it was already saved before trying again.';
  String get couldNotDelete => german
      ? 'Zeile konnte nicht gelöscht werden. Prüfe deine Verbindung und versuche es noch einmal.'
      : 'Could not delete the row. Check your connection and try again.';
  String get couldNotReloadRow => german
      ? 'Zeile konnte nicht neu geladen werden.'
      : 'Could not reload the row.';
  String get couldNotReloadTable => german
      ? 'Tabelle konnte nicht neu geladen werden.'
      : 'Could not reload the table.';
  String get couldNotOpenRow => german
      ? 'Zeile konnte nicht geöffnet werden.'
      : 'Could not open the row.';
  String get blankRow => german ? 'leere Zeile' : 'blank row';
  String get yes => german ? 'Ja' : 'Yes';
  String get no => german ? 'Nein' : 'No';
  String get tryAgain => german ? 'Erneut versuchen' : 'Try again';
  String get loadMore => german ? 'Mehr laden' : 'Load more';
  String get blank => german ? 'Leer' : 'Blank';
  String get share => german ? 'Teilen' : 'Share';
  String shareTitle(String title) =>
      german ? '„$title“ teilen' : 'Share “$title”';
  String get shareDescription => german
      ? 'Personen, mit denen du teilst, sehen diese Tabelle. Bearbeiter können auch Zeilen ändern.'
      : 'People you share with can see this table. Editors can also change its rows.';
  String get onlyYouShare =>
      german ? 'Nur du siehst diese Tabelle.' : 'Only you can see this table.';
  String get loadingSharing =>
      german ? 'Freigabe wird geladen' : 'Loading sharing';
  String get loadingMembers => german
      ? 'Haushaltsmitglieder werden geladen'
      : 'Loading household members';
  String get couldNotLoadSharing => german
      ? 'Freigabe konnte nicht geladen werden.'
      : 'Could not load sharing.';
  String get couldNotLoadMembers => german
      ? 'Haushaltsmitglieder konnten nicht geladen werden.'
      : 'Could not load household members.';
  String get sharingNotRefreshed => german
      ? 'Die Freigabe konnte nicht aktualisiert werden, daher ist unbestätigt, wer Zugriff hat. Lade neu, um es zu prüfen.'
      : 'Sharing could not be refreshed, so who has access is unconfirmed. Reload to check again.';
  String get sharingChanged => german
      ? 'Jemand anderes hat diese Tabelle geändert. Die neuesten Freigaben werden angezeigt; versuche es erneut.'
      : 'Someone else changed this table. The latest sharing settings are shown; try again.';
  String get sharingFailed => german
      ? 'Freigabe konnte nicht geändert werden. Prüfe deine Verbindung und versuche es noch einmal.'
      : 'Could not change sharing. Check your connection and try again.';
  String get reload => german ? 'Neu laden' : 'Reload';
  String get reloadMembers =>
      german ? 'Mitglieder neu laden' : 'Reload members';
  String get peopleWithAccess =>
      german ? 'Personen mit Zugriff' : 'People with access';
  String get shareWith => german ? 'Teilen mit' : 'Share with';
  String get noOneElse => german
      ? 'Niemand sonst ist im Haushalt.'
      : 'No one else is in the household.';
  String get everyoneHasAccess => german
      ? 'Alle im Haushalt haben bereits Zugriff.'
      : 'Everyone in the household already has access.';
  String removeAccess(String name) =>
      german ? 'Zugriff für $name entfernen' : 'Remove access for $name';
  String get export => german ? 'Exportieren' : 'Export';
  String exportTitle(String title) =>
      german ? '„$title“ exportieren' : 'Export “$title”';
  String get exportDescription => german
      ? 'Diese Tabelle wird als ZIP-Datei exportiert, einschließlich herausgefilterter Zeilen. Gespeicherte Kopien bleiben auf diesem Gerät, auch wenn der Zugriff widerrufen wird.'
      : 'This exports the whole table as a ZIP file, including filtered-out rows. Saved copies remain on this device after access is revoked.';
  String get couldNotExport => german
      ? 'Die ZIP-Datei konnte nicht gespeichert werden. Prüfe deine Verbindung und versuche es noch einmal.'
      : 'Could not save the ZIP. Check your connection and try again.';
  String get exportEmpty => german
      ? 'Der Export war leer. Nichts wurde gespeichert.'
      : 'The export was empty. Nothing was saved.';
  String get exportUnavailable => german
      ? 'Dateien speichern ist auf diesem Gerät nicht verfügbar.'
      : 'Saving files is not available on this device.';
  String get saveCancelled =>
      german ? 'Speichern abgebrochen.' : 'Save cancelled.';

  String role(String wire) => switch (wire) {
    'owner' => german ? 'Eigentümer' : 'Owner',
    'editor' => german ? 'Bearbeiter' : 'Editor',
    _ => german ? 'Leser' : 'Reader',
  };

  String kind(String wire) => switch (wire) {
    'decimal' => kindDecimal,
    'date' => kindDate,
    'boolean' => kindBoolean,
    _ => kindText,
  };

  String renameField(String name) =>
      german ? '$name umbenennen' : 'Rename $name';
  String openRow(String summary) =>
      german ? 'Zeile $summary öffnen' : 'Open row $summary';
}
