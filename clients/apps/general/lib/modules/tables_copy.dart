part of 'tables.dart';

final _storedDate = RegExp(r'^(\d{4})-(\d\d)-(\d\d)$');
final _typedDate = RegExp(r'^(\d{1,2})\.(\d{1,2})\.(\d{4})$');
final _typedDecimal = RegExp(r'^(-?\d+),(\d+)$');
final _decimal = RegExp(r'^-?(0|[1-9]\d*)(\.\d+)?$');
final _thousands = RegExp(r'^-?[1-9]\d{0,2}(\.\d{3})+(,\d*)?$');

/// English and German words for the native Tables module.
class _TablesCopy {
  const _TablesCopy({required this.german, required this.formal});

  factory _TablesCopy.of(String locale) {
    final tag = locale.toLowerCase();
    return _TablesCopy(
      german: tag.startsWith('de'),
      formal: tag == StubeLanguage.germanFormal.tag,
    );
  }

  final bool german;

  /// German with "Sie".
  final bool formal;

  /// The language these words are in.
  StubeLanguage get language => switch ((german, formal)) {
    (false, _) => StubeLanguage.english,
    (true, false) => StubeLanguage.german,
    (true, true) => StubeLanguage.germanFormal,
  };

  String _you(String du, String sie) => formal ? sie : du;

  /// A stored value as a person reads and types it. It stays text, so no digit is lost.
  String shown(TableFieldKind kind, String stored) {
    if (!german) return stored;
    return switch (kind) {
      TableFieldKind.decimal => stored.replaceFirst('.', ','),
      TableFieldKind.date => stored.replaceFirstMapped(
        _storedDate,
        (m) => '${m[3]}.${m[2]}.${m[1]}',
      ),
      _ => stored,
    };
  }

  /// A typed value as the server stores it, or what is wrong with it. The server refuses the
  /// same values, but does not say which one.
  ({String text, _TablesText? problem}) typed(
    TableFieldKind kind,
    String text,
  ) {
    final read = _read(kind, text);
    if (read.problem != null || text.isEmpty) return read;
    final stored = read.text;
    final problem = switch (kind) {
      TableFieldKind.decimal when !_decimal.hasMatch(stored) =>
        _TablesText.typeNumber,
      TableFieldKind.decimal when stored.length > 256 =>
        _TablesText.valueTooLong,
      TableFieldKind.date when !_isDate(stored) => _TablesText.typeDate,
      TableFieldKind.text when utf8.encode(stored).length > 65536 =>
        _TablesText.valueTooLong,
      _ => null,
    };
    return (text: stored, problem: problem);
  }

  static bool _isDate(String text) {
    final parts = _storedDate.firstMatch(text);
    if (parts == null) return false;
    final [year, month, day] = [
      for (final part in parts.groups([1, 2, 3])) int.parse(part!),
    ];
    final date = DateTime.utc(year, month, day);
    return year > 0 && date.month == month && date.day == day;
  }

  /// A typed value in the way the server writes it.
  ({String text, _TablesText? problem}) _read(
    TableFieldKind kind,
    String text,
  ) {
    if (!german || text.isEmpty) return (text: text, problem: null);
    switch (kind) {
      case TableFieldKind.decimal:
        // "1.234" is a thousand to one person and a little more than one to another.
        if (_thousands.hasMatch(text)) {
          return (text: text, problem: _TablesText.noThousandsPoint);
        }
        return (
          text: text.replaceFirstMapped(
            _typedDecimal,
            (m) => '${m[1]}.${m[2]}',
          ),
          problem: null,
        );
      case TableFieldKind.date:
        final date = _typedDate.firstMatch(text);
        if (date == null) {
          return (text: text, problem: null);
        }
        return (
          text:
              '${date[3]}-${date[2]!.padLeft(2, '0')}-${date[1]!.padLeft(2, '0')}',
          problem: null,
        );
      case _:
        return (text: text, problem: null);
    }
  }

  /// What was typed in the language of [before], in this one.
  String retyped(TableFieldKind kind, String text, _TablesCopy before) {
    if (german == before.german) return text;
    final read = before.typed(kind, text.trim());
    return read.problem == null ? shown(kind, read.text) : text;
  }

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
      ? _you(
          'Lege eine private Tabelle an, zum Beispiel für alles, was ihr im Haushalt habt.',
          'Legen Sie eine private Tabelle an, zum Beispiel für alles, was es im Haushalt gibt.',
        )
      : 'Create a private table for your household inventory.';
  String get tableName => german ? 'Name der Tabelle' : 'Table name';
  String get createTable => german ? 'Tabelle anlegen' : 'Create table';
  String get onlyYouSee => german
      ? _you(
          'Eine Tabelle siehst nur du, bis du sie teilst.',
          'Eine Tabelle sehen nur Sie, bis Sie sie teilen.',
        )
      : 'Only you see a table until you share it.';
  String get cancel => german ? 'Abbrechen' : 'Cancel';
  String get close => german ? 'Schließen' : 'Close';
  String get save => german ? 'Speichern' : 'Save';
  String get add => german ? 'Hinzufügen' : 'Add';
  String get addRow => german ? 'Zeile hinzufügen' : 'Add row';
  String get newRow => german ? 'Neue Zeile' : 'New row';
  String get rowDetails => german ? 'Zeile' : 'Row details';
  String get newRowDescription => german
      ? _you(
          'Trage ein, was in der neuen Zeile stehen soll.',
          'Tragen Sie ein, was in der neuen Zeile stehen soll.',
        )
      : 'Fill in the values for the new row.';
  String get editRowDescription => german
      ? _you(
          'Ändere die Werte und speichere sie dann.',
          'Ändern Sie die Werte und speichern Sie sie dann.',
        )
      : 'Edit the values, then save.';
  String get readOnlyRowDescription => german
      ? _you(
          'Du kannst diese Zeile ansehen, aber nicht ändern.',
          'Sie können diese Zeile ansehen, aber nicht ändern.',
        )
      : 'You can see this row, but not change it.';
  String get deleteRow => german ? 'Zeile löschen' : 'Delete row';
  String get confirmDeleteRow => german
      ? 'Soll diese Zeile gelöscht werden? Das lässt sich nicht rückgängig machen.'
      : 'Delete this row? This cannot be undone.';
  String get keepRow => german ? 'Zeile behalten' : 'Keep row';
  String get confirmDelete => german ? 'Löschen' : 'Delete';
  String get reloadLatest => german ? 'Neuen Stand laden' : 'Reload latest';
  String get allTables => german ? 'Alle Tabellen' : 'All tables';
  String get renameTable => german ? 'Tabelle umbenennen' : 'Rename table';
  String get columns => german ? 'Spalten' : 'Columns';
  String get addColumn => german ? 'Spalte hinzufügen' : 'Add column';
  String get columnName => german ? 'Name der Spalte' : 'Column name';
  String get rename => german ? 'Umbenennen' : 'Rename';
  String get renameColumn => german ? 'Spalte umbenennen' : 'Rename column';
  String get renameTableDescription => german
      ? 'Nur der Name ändert sich. Die Zeilen bleiben, wie sie sind.'
      : 'Only the name changes. The rows stay as they are.';
  String get addColumnDescription => german
      ? 'In den vorhandenen Zeilen bleibt die neue Spalte leer. Ihre Art lässt sich später nicht ändern.'
      : 'Existing rows leave the new column blank. Its type cannot be changed later.';
  String get renameColumnDescription => german
      ? 'Was schon in der Spalte steht, bleibt erhalten.'
      : 'Existing values stay with this column.';
  String get addColumnsFirst => german
      ? 'Zuerst braucht die Tabelle Spalten, danach kommen Zeilen.'
      : 'Add columns before entering rows.';
  String get type => german ? 'Art' : 'Type';
  String get kindText => german ? 'Text' : 'Text';
  String get kindDecimal => german ? 'Zahl' : 'Decimal';
  String get kindDate => german ? 'Datum' : 'Date';
  String get kindBoolean => german ? 'Ja oder Nein' : 'Boolean';
  String get filter => german ? 'Filtern' : 'Filter';
  String get sort => german ? 'Sortieren' : 'Sort';
  String filteredBy(String column) =>
      german ? 'Gefiltert: $column' : 'Filtered: $column';
  String sortedBy(String column) =>
      german ? 'Sortiert: $column' : 'Sorted: $column';
  String get apply => german ? 'Anwenden' : 'Apply';
  String get clearFilter => german ? 'Filter entfernen' : 'Clear filter';
  String get defaultOrder => german ? 'Standard' : 'Default order';
  String get ascending => german ? 'Aufsteigend' : 'Ascending';
  String get descending => german ? 'Absteigend' : 'Descending';
  String get filterValue => german ? 'Gesuchter Wert' : 'Value';
  String get noThousandsPoint => german
      ? 'Bitte ohne Tausenderpunkt, zum Beispiel 1234,50.'
      : 'Without a separator for thousands, for example 1234.50.';
  String get typeDate => german
      ? 'Bitte mit Tag, Monat und Jahr, zum Beispiel 20.12.2026.'
      : 'With year, month and day, for example 2026-12-20.';
  String get typeNumber => german
      ? 'Bitte eine Zahl, zum Beispiel 1234,50.'
      : 'Enter a number, for example 1234.50.';
  String get valueTooLong => german ? 'Das ist zu lang.' : 'This is too long.';
  String get valueRefused =>
      german ? 'Das passt hier nicht.' : 'This does not fit here.';
  String get nameTooLong =>
      german ? 'Der Name ist zu lang.' : 'The name is too long.';
  String get columnExists => german
      ? 'Eine Spalte mit diesem Namen gibt es schon.'
      : 'There is already a column with this name.';
  String get noRowsTitle => german ? 'Noch keine Zeilen' : 'No rows yet';
  String get noRowsWriter => german
      ? _you('Füge die erste Zeile hinzu.', 'Fügen Sie die erste Zeile hinzu.')
      : 'Add a row to start this table.';
  String get noRowsReader =>
      german ? 'Diese Tabelle hat keine Zeilen.' : 'This table has no rows.';
  String get changedRow => german
      ? _you(
          'Jemand hat diese Zeile inzwischen geändert. Lade den neuen Stand und sieh ihn dir an. Deine Änderungen bleiben hier stehen.',
          'Jemand hat diese Zeile inzwischen geändert. Laden Sie den neuen Stand und sehen Sie ihn sich an. Ihre Änderungen bleiben hier stehen.',
        )
      : 'Someone else changed this row. Reload the latest version to review it; your changes are still here.';
  String get changedTable => german
      ? _you(
          'Jemand hat diese Tabelle inzwischen geändert. Lade den neuen Stand und sieh ihn dir an. Deine Änderung bleibt hier stehen.',
          'Jemand hat diese Tabelle inzwischen geändert. Laden Sie den neuen Stand und sehen Sie ihn sich an. Ihre Änderung bleibt hier stehen.',
        )
      : 'Someone else changed this table. Reload the latest version to review your change; it is still here.';
  String get enterTableName => german
      ? _you(
          'Gib der Tabelle einen Namen.',
          'Geben Sie der Tabelle einen Namen.',
        )
      : 'Enter a table name.';
  String get enterColumnName => german
      ? _you('Gib der Spalte einen Namen.', 'Geben Sie der Spalte einen Namen.')
      : 'Enter a column name.';
  String get couldNotLoadTable => german
      ? 'Die Tabelle konnte nicht geladen werden.'
      : 'Could not load the table.';
  String get couldNotLoadTables => german
      ? 'Die Tabellen konnten nicht geladen werden.'
      : 'Could not load the tables.';
  String get couldNotLoadRows => german
      ? 'Die Zeilen konnten nicht geladen werden.'
      : 'Could not load rows';
  String get couldNotLoadMore => german
      ? 'Weitere Zeilen konnten nicht geladen werden.'
      : 'Could not load more rows';
  String get rowsMoreFailed => german
      ? 'Die übrigen Zeilen konnten nicht geladen werden.'
      : 'The rest of the rows could not be loaded.';
  String get couldNotSave => german
      ? _you(
          'Das konnte nicht gespeichert werden. Prüfe die Verbindung und versuche es noch einmal.',
          'Das konnte nicht gespeichert werden. Prüfen Sie die Verbindung und versuchen Sie es noch einmal.',
        )
      : 'Could not save. Check your connection and try again.';
  String get retryExpired => german
      ? _you(
          'Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sieh erst nach, bevor du es noch einmal versuchst.',
          'Dieser Versuch ist zu lange her, um ihn zu wiederholen, und hat vielleicht geklappt. Sehen Sie erst nach, bevor Sie es noch einmal versuchen.',
        )
      : 'Retry expired. Check whether it was already saved before trying again.';
  String get couldNotDelete => german
      ? _you(
          'Die Zeile konnte nicht gelöscht werden. Prüfe die Verbindung und versuche es noch einmal.',
          'Die Zeile konnte nicht gelöscht werden. Prüfen Sie die Verbindung und versuchen Sie es noch einmal.',
        )
      : 'Could not delete the row. Check your connection and try again.';
  String get couldNotReloadRow => german
      ? 'Die Zeile konnte nicht neu geladen werden.'
      : 'Could not reload the row.';
  String get couldNotReloadTable => german
      ? 'Die Tabelle konnte nicht neu geladen werden.'
      : 'Could not reload the table.';
  String get couldNotOpenRow => german
      ? 'Die Zeile konnte nicht geöffnet werden.'
      : 'Could not open the row.';
  String get blankRow => german ? 'ohne Inhalt' : 'blank row';
  String get yes => german ? 'Ja' : 'Yes';
  String get no => german ? 'Nein' : 'No';
  String get tryAgain => german ? 'Noch einmal versuchen' : 'Try again';
  String get loadMore => german ? 'Mehr laden' : 'Load more';
  String get blank => german ? 'Leer' : 'Blank';
  String get share => german ? 'Teilen' : 'Share';
  String shareTitle(String title) =>
      german ? '„$title“ teilen' : 'Share “$title”';
  String get shareDescription => german
      ? _you(
          'Andere sehen diese Tabelle, sobald du sie mit ihnen teilst. „Ändern“ heißt, auch ihre Zeilen zu ändern.',
          'Andere sehen diese Tabelle, sobald Sie sie mit ihnen teilen. „Ändern“ heißt, auch ihre Zeilen zu ändern.',
        )
      : 'People you share with can see this table. Editors can also change its rows.';
  String get onlyYouShare => german
      ? _you('Diese Tabelle siehst nur du.', 'Diese Tabelle sehen nur Sie.')
      : 'Only you can see this table.';
  String get loadingSharing => german ? 'Wird geladen' : 'Loading sharing';
  String get loadingMembers => german
      ? 'Mitglieder des Haushalts werden geladen'
      : 'Loading household members';
  String get couldNotLoadSharing => german
      ? 'Das Teilen konnte nicht geladen werden.'
      : 'Could not load sharing.';
  String get couldNotLoadMembers => german
      ? 'Die Mitglieder des Haushalts konnten nicht geladen werden.'
      : 'Could not load household members.';
  String get sharingNotRefreshed => german
      ? _you(
          'Es konnte nicht nachgesehen werden, wer die Tabelle jetzt sieht. Lade neu, um noch einmal nachzusehen.',
          'Es konnte nicht nachgesehen werden, wer die Tabelle jetzt sieht. Laden Sie neu, um noch einmal nachzusehen.',
        )
      : 'Sharing could not be refreshed, so who has access is unconfirmed. Reload to check again.';
  String get sharingChanged => german
      ? _you(
          'Jemand hat diese Tabelle inzwischen geändert. Jetzt ist der neue Stand zu sehen. Versuche es noch einmal.',
          'Jemand hat diese Tabelle inzwischen geändert. Jetzt ist der neue Stand zu sehen. Versuchen Sie es noch einmal.',
        )
      : 'Someone else changed this table. The latest sharing settings are shown; try again.';
  String get sharingFailed => german
      ? _you(
          'Der Zugriff konnte nicht geändert werden. Prüfe die Verbindung und versuche es noch einmal.',
          'Der Zugriff konnte nicht geändert werden. Prüfen Sie die Verbindung und versuchen Sie es noch einmal.',
        )
      : 'Could not change sharing. Check your connection and try again.';
  String get reload => german ? 'Neu laden' : 'Reload';
  String get reloadMembers =>
      german ? 'Mitglieder neu laden' : 'Reload members';
  String get peopleWithAccess =>
      german ? 'Wer die Tabelle sieht' : 'People with access';
  String get shareWith => german ? 'Teilen mit' : 'Share with';
  String get noOneElse => german
      ? _you(
          'Außer dir ist niemand im Haushalt.',
          'Außer Ihnen ist niemand im Haushalt.',
        )
      : 'No one else is in the household.';
  String get everyoneHasAccess => german
      ? 'Alle im Haushalt haben schon Zugriff.'
      : 'Everyone in the household already has access.';
  String removeAccess(String name) =>
      german ? 'Zugriff für $name beenden' : 'Remove access for $name';
  String get export => german ? 'Exportieren' : 'Export';
  String exportTitle(String title) =>
      german ? '„$title“ exportieren' : 'Export “$title”';
  String get exportDescription => german
      ? 'Die ganze Tabelle wird als ZIP-Datei gespeichert, auch die Zeilen, die der Filter gerade ausblendet. Die Datei bleibt auf diesem Gerät, auch wenn der Zugriff später endet.'
      : 'This exports the whole table as a ZIP file, including filtered-out rows. Saved copies remain on this device after access is revoked.';
  String get couldNotExport => german
      ? _you(
          'Die ZIP-Datei konnte nicht gespeichert werden. Prüfe die Verbindung und versuche es noch einmal.',
          'Die ZIP-Datei konnte nicht gespeichert werden. Prüfen Sie die Verbindung und versuchen Sie es noch einmal.',
        )
      : 'Could not save the ZIP. Check your connection and try again.';
  String get exportEmpty => german
      ? 'Die Datei war leer. Es wurde nichts gespeichert.'
      : 'The export was empty. Nothing was saved.';
  String get exportUnavailable => german
      ? 'Auf diesem Gerät lassen sich keine Dateien speichern.'
      : 'Saving files is not available on this device.';
  String get saveCancelled =>
      german ? 'Es wurde nichts gespeichert.' : 'Save cancelled.';

  String role(String wire) => switch (wire) {
    'owner' => german ? 'Eigene Tabelle' : 'Owner',
    'editor' => german ? 'Ändern' : 'Editor',
    _ => german ? 'Ansehen' : 'Reader',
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
