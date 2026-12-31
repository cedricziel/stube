import { mounts as du } from "./mounts-de.ts";
import type { MountsTexts } from "./mounts-en.ts";

const AGAIN = "Prüfen Sie die Verbindung und versuchen Sie es noch einmal.";

/** Folders on the server's own disks in German with "Sie": only the texts that differ. */
export const mounts: MountsTexts = {
  ...du,
  intro:
    "Das sind Ordner auf den Festplatten des Servers. Sie können die Dateien darin öffnen und herunterladen. „Dateien“ ändert auf der Festplatte nie etwas.",
  inLocked: "An einem Ort, den Sie nicht öffnen können",
  state: { ...du.state, held: "Wartet auf Sie" },
  advice: {
    ...du.advice,
    held: (count, shown) =>
      du.advice.held(count, shown).replace("du bestätigst", "Sie bestätigen"),
    notOffered:
      "Dieser Ordner wird Ihrem Haushalt nicht mehr angeboten. Wenden Sie sich an die Person, die den Server betreibt, oder trennen Sie den Ordner.",
    serverFolder:
      "Die Person, die den Server betreibt, muss dafür einen anderen Ordner wählen. Bis dahin lässt sich dieser hier nicht öffnen. Wenden Sie sich an sie, oder trennen Sie den Ordner.",
    replaced:
      "An dieser Stelle ist jetzt eine andere Festplatte. „Dateien“ verwendet sie erst, wenn Sie zustimmen.",
    empty: (count, shown) =>
      du.advice
        .empty(count, shown)
        .replace(
          "Schließe sie an und prüfe",
          "Schließen Sie sie an und prüfen Sie",
        ),
    missing:
      "Der Ordner ist nicht da. Vielleicht ist seine Festplatte aus oder nicht angeschlossen. Schließen Sie sie an und prüfen Sie dann noch einmal.",
    back: "Der Ordner ist wieder da. Prüfen Sie noch einmal, um ihn jetzt zu verwenden.",
  },
  readingKept: (name, why) =>
    why === null
      ? `Das Lesen von „${name}“ wurde nicht geändert. ${AGAIN}`
      : du.readingKept(name, why),
  detach: {
    ...du.detach,
    lost: "Für diese Dateien gehen Favoriten und Plätze in Alben verloren, auch wenn Sie den Ordner wieder verbinden.",
    failed: (name, why) =>
      why === null
        ? `„${name}“ wurde nicht getrennt. ${AGAIN}`
        : du.detach.failed(name, why),
  },
  empty: {
    ...du.empty,
    about:
      "Bestätigen Sie das nur, wenn der Ordner leer sein soll. Wenn nur seine Festplatte nicht angeschlossen ist, schließen Sie sie an und prüfen Sie dann noch einmal.",
  },
  attach: {
    ...du.attach,
    choose: "Wählen Sie, wo der Ordner erscheinen soll.",
    onlyYou:
      "In „Eigene Dateien“ sehen nur Sie diese Dateien, außer wenn der gewählte Ordner geteilt ist.",
  },
  banner: { ...du.banner, lastKnown: "Sie sehen, was zuletzt darin war." },
};
