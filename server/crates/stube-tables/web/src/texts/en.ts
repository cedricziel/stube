/** A typed number as the server stores it, or what to say about it. */
export type TypedDecimal = { value: string } | { problem: string };

/** Tables in English. */
export const en = {
  /** What a column holds. */
  kinds: {
    text: "Text",
    decimal: "Decimal",
    date: "Date",
    boolean: "Boolean",
  },
  /** Stored numbers and dates as a person reads and types them. They stay text, so no digit is lost. */
  values: {
    decimal: (stored: string) => stored,
    date: (stored: string) => stored,
    typedDecimal: (typed: string): TypedDecimal => ({ value: typed }),
  },
  yes: "Yes",
  no: "No",
  blankRow: "blank row",
  roles: { owner: "Owner", editor: "Editor", reader: "Reader" },

  /** On the buttons of several dialogs. */
  buttons: {
    more: "More actions",
    cancel: "Cancel",
    close: "Close",
    save: "Save",
    reload: "Reload",
    tryAgain: "Try again",
    refresh: "Refresh",
    share: "Share",
  },
  tableName: "Table name",
  enterTableName: "Enter a table name.",
  noAnswer: "Could not save. Check your connection and try again.",
  notConfirmed:
    "Could not confirm the save. Try again: this change is made only once.",

  /** The list of all tables. */
  list: {
    title: "Tables",
    yours: "Your tables",
    create: "New table",
    loading: "Loading tables",
    loadingOne: "Loading table",
    loadFailed: "Could not load tables",
    loadOneFailed: "Could not load the table",
    openAppFailed: "Could not open the app",
    notFound: "Not found",
    empty: "No tables yet",
    start: "Create a private table for your household inventory.",
  },
  create: {
    title: "New table",
    about: "Only you see a table until you share it.",
    action: "Create table",
    failed: "Could not create the table",
    tooOld:
      "This create is too old to repeat, and may have worked. Check the tables before creating it again.",
    notConfirmed:
      "Could not confirm the table was created. Try again: it is made only once.",
  },

  /** One table with its rows. */
  table: {
    all: "All tables",
    export: "Export",
    columns: "Columns",
    rename: "Rename table",
    newRow: "New row",
    addColumn: "Add column",
    columnsFirst: "Add columns before entering rows.",
    columnList: "Table columns",
    renameColumn: "Rename",
    renameThis: (column: string) => `Rename ${column}`,
    loadFailed: "Could not load rows",
    moreFailed: "Could not load more rows",
    restFailed: "The rest of the rows could not be loaded.",
    openFailed: "Could not open the row",
    row: "Row",
    open: "Open",
    openThis: (row: string) => `Open row ${row}`,
    empty: "No rows yet",
    start: "Add a row to start this table.",
    noRows: "This table has no rows.",
    /** In place of the rows when the filter finds none. */
    noMatch: "No matching rows",
  },
  filter: {
    label: "Filter and sort",
    column: "Filter column",
    chooseColumn: "Choose column",
    value: "Filter value",
    /** What to type for a column that holds yes or no. */
    true: "true",
    false: "false",
    boolean: "true or false",
    enterBoolean: "Enter true or false.",
    clear: "Clear filter",
    /** What is filtered and sorted, where the controls are out of sight. */
    applied: (column: string, value: string) => `${column}: ${value}`,
    sorted: (column: string, descending: boolean) =>
      `Sorted by ${column}, ${descending ? "descending" : "ascending"}`,
    clearSort: "Clear sort",
    sort: "Sort by",
    defaultOrder: "Default order",
    direction: "Sort direction",
    ascending: "Ascending",
    descending: "Descending",
  },

  row: {
    create: "New row",
    title: "Row details",
    cannotAdd: "You can no longer add rows to this table.",
    cannotChange: "You can see this row, but not change it.",
    fillIn: "Fill in the values for the new row.",
    edit: "Edit the values, then save.",
    add: "Add row",
    nowChecked: (yes: boolean) => `Now ${yes ? "yes" : "no"} in the saved row.`,
    nowValue: (value: string) =>
      value === ""
        ? "Now empty in the saved row."
        : `Now “${value}” in the saved row.`,
    tooOld:
      "This save is too old to repeat, and may have worked. Look at the rows before saving again.",
    conflict:
      "Someone else changed this row. Reload the newer version to review it; your changes are still here.",
    reloadFailed: "Could not reload the row",
    remove: "Delete row",
    removeAsk: "Delete this row? This cannot be undone.",
    keep: "Keep row",
    removeAction: "Delete",
    removeNoAnswer:
      "Could not delete the row. Check your connection and try again.",
    removeNotConfirmed:
      "Could not confirm the delete. Try again: the row is deleted only once.",
    removeConflict:
      "Someone else changed this row. Reload the newer version before deleting it.",
  },

  /** The names of a table and its columns. */
  schema: {
    renameTable: "Rename table",
    aboutTable: "Only the name changes. The rows stay as they are.",
    addColumn: "Add column",
    aboutNew:
      "Existing rows leave the new column blank. Its type cannot be changed later.",
    renameColumn: "Rename column",
    aboutColumn: "Existing values stay with this column.",
    columnName: "Column name",
    enterColumnName: "Enter a column name.",
    type: "Type",
    add: "Add",
    now: (name: string) => `Now “${name}” in the saved table.`,
    tooOld:
      "This save is too old to repeat, and may have worked. Reload the table before saving again.",
    conflict:
      "Someone else changed this table. Reload the newer version to review your change; it is still here.",
    reloadFailed: "Could not reload the table",
  },

  share: {
    title: (table: string) => `Share “${table}”`,
    about:
      "People you share with can see this table. Editors can also change its rows.",
    loading: "Loading sharing",
    loadFailed: "Could not load sharing",
    people: "People with access",
    accessOf: (person: string) => `Access for ${person}`,
    remove: (person: string) => `Remove access for ${person}`,
    onlyYou: "Only you can see this table.",
    loadingMembers: "Loading household members…",
    membersFailed: "Could not load household members",
    reloadMembers: "Reload members",
    person: "Person",
    choosePerson: "Choose person",
    access: "Access",
    noOneElse: "No one else is in the household.",
    everyone: "Everyone in the household already has access.",
    done: "Done",
    refreshFailed: "Could not refresh sharing",
    notRefreshed: "Sharing could not be refreshed.",
    notRefreshedWhy: (why: string) => `Sharing could not be refreshed. ${why}`,
    tooOld:
      "This change is too old to repeat. Review who has access and try again.",
    noAnswer: "Could not change sharing. Check your connection and try again.",
    conflict:
      "Someone else changed this table. The latest sharing settings are shown; try again.",
    notConfirmed:
      "Could not confirm the change. Try again: it is made only once.",
  },

  /** A table that the household opens like an app. */
  app: {
    publish: "Publish as app",
    about:
      "Everyone who can already see this table will find the app in their launcher. Removing the app later keeps this table and its sharing unchanged.",
    name: "App name",
    enterName: "Enter an app name.",
    icon: "Icon",
    icons: {
      grid: "Grid",
      folder: "Folder",
      list: "List",
      archive: "Archive",
      document: "Document",
      check: "Check",
    },
    action: "Publish",
    tooOld:
      "This publish is too old to repeat. Check the apps before trying again.",
    notConfirmed:
      "Could not confirm the app was published. Try again: it is made only once.",
    checking: "Checking published apps",
    checkAgain: "Check published apps again",
    remove: "Remove app",
    removeAsk: (app: string) => `Remove app “${app}”?`,
    aboutRemove:
      "The app disappears from launchers and its link stops working. The table and its sharing stay unchanged.",
    removeTooOld:
      "This removal is too old to repeat. Check the published apps before trying again.",
    removeNotConfirmed:
      "Could not confirm the removal. Try again. It is removed only once.",
  },

  export: {
    title: (table: string) => `Export “${table}”`,
    about:
      "This exports the whole table as a ZIP file, including filtered-out rows. Downloaded copies remain on this device after access is revoked.",
    action: "Save ZIP",
    failed: "Could not export the table",
    noArchive: "The server did not send a ZIP archive. Nothing was saved.",
    empty: "The export was empty. Nothing was saved.",
    /** The name of the file for a table whose own name cannot be one. */
    file: "table",
  },
};
