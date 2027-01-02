import type { Texts } from "./index.ts";

const tasks = (count: number) =>
  count === 1 ? "1 Aufgabe" : `${String(count)} Aufgaben`;

const everyone = "Alle in diesem Haushalt außer Gästen";

/** Tasks in German with "du"; `de-formal.ts` has the texts that differ with "Sie". */
export const de: Texts = {
  title: "Aufgaben",
  page: "Aufgaben im Haushalt",
  nav: "Listen im Haushalt",
  cancel: "Abbrechen",
  save: "Speichern",
  delete: "Löschen",
  edit: "Bearbeiten",
  editNamed: (name) => `${name} bearbeiten`,
  refresh: "Neu laden",
  more: "Weitere Aktionen",
  due: { overdue: "Überfällig", today: "Heute", tomorrow: "Morgen" },
  day: (stored) => stored.split("-").reverse().join("."),
  // Only the names that nobody has changed. What is stored stays.
  listName: (name, isPrivate, first) => {
    if (isPrivate && name === "Private") return "Privat";
    if (first === "shopping" && name === "Shopping") return "Einkaufen";
    if (first === "chores" && name === "Chores") return "Hausarbeit";
    return name;
  },
  groups: {
    you: "Nur du",
    people: "Mit einigen Personen geteilt",
    household: "Mit dem Haushalt geteilt",
    all: "Listen",
  },
  mark: {
    you: " · Nur du",
    from: (owner) => ` · Von ${owner ?? "einer anderen Person"}`,
    shared: " · Geteilt",
    ownerless: " · Gehört niemandem mehr",
  },
  lists: {
    new: "Neue Liste",
    edit: "Liste bearbeiten",
    delete: "Liste löschen",
    share: "Teilen",
    shareNamed: "Liste teilen",
    leave: "Liste verlassen",
    takeOver: "Liste übernehmen",
    open: "Öffnen",
    deleted: "Gelöschte Listen",
    choose: "Wähle eine Liste, um ihre Aufgaben zu sehen.",
    empty: "In dieser Liste ist nichts zu tun.",
    denied: "Du hast keinen Zugriff mehr auf diese Liste.",
    connect: "Handy verbinden",
    connectElsewhere:
      "Öffne die Einstellungen im Web und wähle „App-Passwörter und Token“.",
  },
  audience: {
    people: (others, named) => {
      if (others === undefined) return "du und andere Personen";
      const shown = named.slice(0, 3);
      const rest = others - shown.length;
      const more = `${String(rest)} weitere ${rest === 1 ? "Person" : "Personen"}`;
      const all = ["du", ...shown, ...(rest ? [more] : [])];
      return `${all.slice(0, -1).join(", ")} und ${all.at(-1) ?? ""}`;
    },
    you: (change) =>
      `Nur du kannst die Aufgaben in dieser Liste sehen${change ? " und bearbeiten" : ""}.`,
    chosen: (who) => `Die Aufgaben in dieser Liste sehen: ${who}.`,
    everyone: `${everyone} können die Aufgaben in dieser Liste sehen.`,
    edit: (one) =>
      `${everyone} können ${one ? "diese Liste" : "diese Listen"} sehen und bearbeiten.`,
    onlyLook: () => "Ändern kannst du hier nichts.",
    more: (owner) =>
      `${owner ?? "Wem die Liste gehört,"} kann sie mit weiteren Personen teilen.`,
    ownerless: (look, take) => {
      const can = [
        ...(look ? ["nur ansehen"] : []),
        ...(take ? ["übernehmen"] : []),
      ];
      return `Diese Liste gehört niemandem mehr.${can.length ? ` Du kannst sie ${can.join(" oder ")}.` : ""}`;
    },
  },
  form: {
    name: "Name der Liste",
    tooLong: "Höchstens 80 Zeichen.",
    who: "Wer sie sieht",
    you: "Nur du",
    household: "Alle in deinem Haushalt",
    householdAbout:
      "Außer Gästen. Alle anderen können auch die Aufgaben und die Liste ändern.",
    create: "Erstellen",
  },
  task: {
    label: "Aufgabe",
    placeholder: "Was ist zu tun?",
    add: "Hinzufügen",
    weekly: "Jede Woche wiederholen",
    due: "Termin",
    assigned: "Wer sie erledigt",
    unassigned: "Niemand",
    name: "Name",
    many: "Aufgaben, eine pro Zeile",
    addMany: (count) => `${tasks(count)} hinzufügen`,
    tooMany: (count) =>
      `Höchstens 100 Aufgaben auf einmal. Das sind ${String(count)}.`,
    tooLong: (line, start) =>
      `Aufgabe ${String(line)} hat mehr als 200 Zeichen: „${start}…“`,
    due_on: (who) => `Jede Woche · ${who === undefined ? "" : `${who} · `}`,
    onPhone: "Name und Datum in der Erinnerungs- oder Kalender-App ändern.",
    saveFirst: "Speichere deine Änderungen, bevor du die Aufgabe verschiebst.",
  },
  complete: {
    done: "Erledigen",
    takeOver: "Übernehmen und erledigen",
    undo: "Wieder öffnen",
    named: (name, takeOver) =>
      `${name} ${takeOver ? "übernehmen und erledigen" : "erledigen"}`,
    refused: (name, why) => `„${name}“: ${why}`,
    lost: (name, waiting) =>
      `Die Änderung an „${name}“ wurde nicht bestätigt.${
        waiting
          ? ` ${waiting === 1 ? "1 weitere Änderung wartet" : `${String(waiting)} weitere Änderungen warten`}.`
          : ""
      }`,
    takes: "Wer sie erledigt, übernimmt sie.",
    onPhone: (done) =>
      done
        ? "In der Erinnerungs- oder Kalender-App wieder öffnen."
        : "In der Erinnerungs- oder Kalender-App abhaken.",
  },
  completed: {
    title: (count) => `Erledigt (${String(count)})`,
    clear: "Erledigte löschen",
    cleared: (count) =>
      count === 1
        ? "1 erledigte Aufgabe wurde gelöscht."
        : `${String(count)} erledigte Aufgaben wurden gelöscht.`,
    undo: "Löschen rückgängig machen",
    none: "Es war nichts mehr zu löschen.",
  },
  menu: {
    of: (name) => `Aktionen für ${name}`,
    move: "Verschieben …",
    moveTo: (list) => `In „${list}“ verschieben`,
    moveOf: (name) => `Neue Liste für ${name} wählen`,
  },
  move: {
    title: (name, list) => `„${name}“ in die Liste „${list}“ verschieben?`,
    action: (list) => `In „${list}“ verschieben`,
    done: (name, list) => `„${name}“ wurde in „${list}“ verschoben.`,
    seen: (seen) =>
      seen.by === "you"
        ? "Dann siehst nur du sie. Für die anderen verschwindet sie."
        : seen.by === "people"
          ? `Diese Aufgabe sehen dann: ${seen.who}.${seen.others ? " Für alle anderen verschwindet sie." : ""}`
          : `Dann können ${everyone.replace("Alle", "alle")} sie sehen${seen.change ? " und ändern" : ""}.`,
    notes:
      " Was du auf dem Handy ergänzt hast, zum Beispiel Notizen, geht mit.",
    yours: " Danach ist es deine Aufgabe.",
  },
  did: {
    deleted: (name) => `„${name}“ wurde gelöscht.`,
    undoDelete: "Löschen rückgängig machen",
    restored: (name) => `„${name}“ wurde wiederhergestellt.`,
    listRestored: (name) => `Die Liste „${name}“ wurde wiederhergestellt.`,
    listDeleted: (name, restorable) =>
      `Die Liste „${name}“ wurde gelöscht.${restorable ? " Du kannst sie unter „Gelöschte Listen“ wiederherstellen." : ""}`,
    left: (name) => `Du hast die Liste „${name}“ verlassen.`,
  },
  state: {
    unconfirmed: "Die Änderung wurde nicht bestätigt.",
    retry: "Noch einmal versuchen",
    saving: "Wird gespeichert …",
    refreshing: "Wird neu geladen …",
    invalid: "Prüfe die Angaben und versuche es noch einmal.",
    conflict:
      "Die Liste hat sich geändert. Sieh sie dir an, bevor du es noch einmal versuchst.",
    stale:
      "Das Neuladen hat nicht geklappt. Die Liste ist vielleicht veraltet.",
  },
  problems: {
    taskGone: "Diese Aufgabe wurde schon entfernt.",
    listGone: "Diese Liste wurde entfernt.",
    listAlreadyGone: "Diese Liste wurde schon entfernt.",
    taskOrListGone: "Diese Aufgabe oder Liste wurde entfernt.",
    undoGone: "Das lässt sich nicht mehr rückgängig machen.",
    notShared: "Diese Liste ist nicht mehr mit dir geteilt.",
    tooLate: (name) => `„${name}“ lässt sich nicht mehr wiederherstellen.`,
    notEmpty:
      "Diese Liste hat noch Aufgaben. Lösche die Aufgaben und versuche es dann noch einmal.",
    denied: "Das darfst du nicht mehr. Deshalb wurde nichts geändert.",
    tooMany:
      "Du hast 20 eigene Listen. Mehr kann eine Person nicht haben. Eine gelöschte zählt noch 30 Tage.",
    assignee:
      "Diese Person kann die Liste nicht ändern. Wähle eine Person, die das kann.",
    refused: () =>
      "Der Server nimmt diesen Namen nicht an. Wähle einen anderen.",
    listChanged: (name) =>
      `Jemand anderes hat diese Liste geändert. Sie heißt jetzt „${name}“.`,
    taskChanged: (now) =>
      `Jemand anderes hat diese Aufgabe geändert. Sie ist jetzt ${now}.`,
  },
  now: {
    once: (name, done) => `„${name}“${done ? ", erledigt" : ""}`,
    weekly: (name, who, day) =>
      `„${name}“, ${who === undefined ? "" : `${who}, `}${day}`,
  },
  deleteList: {
    title: (name) => `„${name}“ löschen?`,
    about: (count, shared) =>
      [
        count
          ? `Die Liste wird mit ${count === 1 ? "ihrer Aufgabe" : `ihren ${tasks(count)}`} gelöscht.`
          : "Die Liste wird gelöscht. Sie hat keine Aufgaben.",
        ...(shared ? ["Die anderen sehen sie dann nicht mehr."] : []),
        "Du kannst sie 30 Tage lang unter „Gelöschte Listen“ wiederherstellen.",
        ...(shared ? ["Nach dem Wiederherstellen siehst nur du sie."] : []),
      ].join(" "),
  },
  leave: {
    title: (name) => `„${name}“ verlassen?`,
    people: (name, owner, ownerless) =>
      `Du siehst „${name}“ und die Aufgaben darin nicht mehr, auch nicht auf deinen Handys. ${ownerless ? "Die Liste gehört niemandem mehr, der sie wieder mit dir teilen könnte" : `${owner ? `Nur ${owner}` : "Nur wem die Liste gehört,"} kann sie wieder mit dir teilen`}.`,
    household: (name, change) =>
      `Damit endet nur die Freigabe mit deinem Namen. „${name}“ siehst du weiter, weil die Liste mit dem ganzen Haushalt geteilt ist${change ? ". Vielleicht kannst du sie dann nicht mehr ändern" : ""}.`,
  },
  takeOver: {
    title: (name) => `„${name}“ übernehmen?`,
    about: (change) =>
      `Diese Liste gehört niemandem mehr. Danach gehört sie dir, und du kannst ${change ? "" : "ihre Aufgaben ändern und "}sie teilen, umbenennen und löschen. Für alle anderen bleibt alles gleich.`,
    done: (name) => `Die Liste „${name}“ gehört jetzt dir.`,
    taken: "Diese Liste gehört inzwischen jemandem.",
  },
  share: { kind: "Liste", one: "Aufgabe", many: "Aufgaben" },
  shareAbout:
    "„Ansehen“ heißt, die Aufgaben zu sehen. „Ändern“ heißt auch, sie hinzuzufügen, zu ändern und zu löschen. Die Liste teilen, umbenennen und löschen kann nur, wer sie angelegt hat.",
  deletedLists: {
    title: "Gelöschte Listen",
    about:
      "Eine Liste kannst du 30 Tage lang mit allen ihren Aufgaben wiederherstellen. Nur du siehst sie.",
    row: (count, until) =>
      tasks(count) + (until === undefined ? "" : `, bis ${until}`),
    none: "Du hast keine gelöschten Listen.",
  },
  recent: {
    title: "Zuletzt gelöscht",
    about: (seen) =>
      `Eine Aufgabe kannst du 30 Tage lang wiederherstellen. ${
        {
          you: "Nur du siehst das hier.",
          owner:
            "Die anderen sehen nur, was gelöscht wurde, während sie die Liste sehen konnten.",
          guest:
            "Du siehst, was gelöscht wurde, seit die Liste mit dir geteilt ist.",
          all: "Das hier sehen alle, die diese Liste verwenden können.",
        }[seen]
      }`,
    several: (count) => `${String(count)} erledigte Aufgaben`,
    until: (day) => `Noch bis ${day}`,
    severalUntil: (names, more, day) =>
      `${names.join(", ")}${more > 0 ? ` und ${String(more)} weitere` : ""}, bis ${day}`,
    none: "In den letzten 30 Tagen wurde nichts aus dieser Liste gelöscht.",
    unread: "Die gelöschten Aufgaben konnten nicht geladen werden.",
    unknown:
      "Der Server hat nicht geantwortet. Deshalb ist nicht klar, ob das wiederhergestellt wurde. Versuche es noch einmal: Wiederhergestellt wird nur einmal.",
  },
};
