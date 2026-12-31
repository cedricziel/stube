import { de } from "./de.ts";
import type { Texts } from "./index.ts";

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: Texts = {
  ...de,
  groups: { ...de.groups, you: "Nur Sie" },
  mark: { ...de.mark, you: " · Nur Sie" },
  lists: {
    ...de.lists,
    choose: "Wählen Sie eine Liste, um ihre Aufgaben zu sehen.",
    denied: "Sie haben keinen Zugriff mehr auf diese Liste.",
    connectElsewhere:
      "Öffnen Sie die Einstellungen im Web und wählen Sie „App-Passwörter und Token“.",
  },
  audience: {
    ...de.audience,
    people: (others, named) =>
      de.audience.people(others, named).replace(/^du/, "Sie"),
    you: (change) => de.audience.you(change).replace("du kannst", "Sie können"),
    ownerless: (look, take) =>
      de.audience.ownerless(look, take).replace("Du kannst", "Sie können"),
    onlyLook: () => "Ändern können Sie hier nichts.",
  },
  form: {
    ...de.form,
    you: "Nur Sie",
    household: "Alle in Ihrem Haushalt",
  },
  task: {
    ...de.task,
    saveFirst:
      "Speichern Sie Ihre Änderungen, bevor Sie die Aufgabe verschieben.",
  },
  move: {
    ...de.move,
    seen: (seen) =>
      seen.by === "you"
        ? "Dann sehen nur Sie diese Aufgabe. Für die anderen verschwindet sie."
        : de.move.seen(seen),
    notes:
      " Was Sie auf dem Handy ergänzt haben, zum Beispiel Notizen, geht mit.",
    yours: " Danach ist es Ihre Aufgabe.",
  },
  did: {
    ...de.did,
    listDeleted: (name, restorable) =>
      de.did
        .listDeleted(name, restorable)
        .replace("Du kannst sie", "Sie können sie"),
    left: (name) => `Sie haben die Liste „${name}“ verlassen.`,
  },
  state: {
    ...de.state,
    invalid: "Prüfen Sie die Angaben und versuchen Sie es noch einmal.",
    conflict:
      "Die Liste hat sich geändert. Sehen Sie sie sich an, bevor Sie es noch einmal versuchen.",
  },
  problems: {
    ...de.problems,
    notShared: "Diese Liste ist nicht mehr mit Ihnen geteilt.",
    notEmpty:
      "Diese Liste hat noch Aufgaben. Löschen Sie die Aufgaben und versuchen Sie es dann noch einmal.",
    denied: "Das dürfen Sie nicht mehr. Deshalb wurde nichts geändert.",
    tooMany:
      "Sie haben 20 eigene Listen. Mehr kann eine Person nicht haben. Eine gelöschte zählt noch 30 Tage.",
    assignee:
      "Diese Person kann die Liste nicht ändern. Wählen Sie eine Person, die das kann.",
    refused: () =>
      "Der Server nimmt diesen Namen nicht an. Wählen Sie einen anderen.",
  },
  deleteList: {
    ...de.deleteList,
    about: (count, shared) =>
      de.deleteList
        .about(count, shared)
        .replace("Du kannst sie", "Sie können sie")
        .replace("siehst nur du sie", "sehen nur Sie die Liste"),
  },
  leave: {
    ...de.leave,
    people: (name, owner, ownerless) =>
      `Sie sehen „${name}“ und die Aufgaben darin nicht mehr, auch nicht auf Ihren Handys. ${ownerless ? "Die Liste gehört niemandem mehr, der sie wieder mit Ihnen teilen könnte" : `${owner ? `Nur ${owner}` : "Nur wem die Liste gehört,"} kann sie wieder mit Ihnen teilen`}.`,
    household: (name, change) =>
      `Damit endet nur die Freigabe mit Ihrem Namen. „${name}“ sehen Sie weiter, weil die Liste mit dem ganzen Haushalt geteilt ist${change ? ". Vielleicht können Sie sie dann nicht mehr ändern" : ""}.`,
  },
  takeOver: {
    ...de.takeOver,
    about: (change) =>
      de.takeOver
        .about(change)
        .replace(
          "gehört sie dir, und du kannst",
          "gehört sie Ihnen, und Sie können",
        ),
    done: (name) => `Die Liste „${name}“ gehört jetzt Ihnen.`,
  },
  deletedLists: {
    ...de.deletedLists,
    about:
      "Eine Liste können Sie 30 Tage lang mit allen ihren Aufgaben wiederherstellen. Nur Sie sehen diese Listen.",
    none: "Sie haben keine gelöschten Listen.",
  },
  recent: {
    ...de.recent,
    about: (seen) =>
      de.recent
        .about(seen)
        .replace("kannst du", "können Sie")
        .replace("Nur du siehst das hier", "Nur Sie sehen das hier")
        .replace("Du siehst, was", "Sie sehen, was")
        .replace("mit dir", "mit Ihnen"),
    unknown: de.recent.unknown.replace(
      "Versuche es noch einmal",
      "Versuchen Sie es noch einmal",
    ),
  },
};
