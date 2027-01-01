/** Adding to an album in German, in the words of the phone app: "du", then where "Sie" differs. */
import type { AddAlbumTexts } from "./add-en.ts";

function words(polite: boolean): AddAlbumTexts {
  const say = (informal: string, formal: string): string =>
    polite ? formal : informal;
  return {
    title: "Zu Album hinzufügen",
    albums: "Alben",
    choose: say("Wähle ein Album", "Wählen Sie ein Album"),
    none: `${say("Du hast", "Sie haben")} noch keine Alben. ${say("Erstelle", "Erstellen Sie")} eines, um diese Fotos hinzuzufügen.`,
    moreFailed: "Weitere Alben konnten nicht geladen werden.",
    sharedFailed: `Die mit ${say("dir", "Ihnen")} geteilten Alben konnten nicht geladen werden.`,
    cancel: "Abbrechen",
    add: "Hinzufügen",
    retry: "Noch einmal versuchen",
    audience: {
      loading: "Es wird geprüft, wer das Album sehen kann",
      failed: "Es ließ sich nicht prüfen, wer dieses Album sehen kann.",
      tryAgain: "Noch einmal versuchen",
      refused: `Zu diesem Album ${say("kannst du", "können Sie")} nichts hinzufügen.`,
      nobody: `Außer ${say("dir", "Ihnen")} kann gerade niemand dieses Album sehen.`,
      everyone: "Alle im Haushalt",
      unnamed: (count, others) =>
        `${String(count)} ${others ? "weitere " : ""}${count === 1 ? "Person" : "Personen"}`,
      list: "de",
      note: (who, several, sharer) => {
        const later =
          sharer === undefined
            ? ""
            : `${sharer ?? "Die Person, der es gehört,"} kann es später mit weiteren Personen teilen. `;
        return `${who} ${several ? "können" : "kann"} dieses Album sehen. ${later}Wer das Album sieht, kann die Originale herunterladen. Darin steht, wo die Fotos aufgenommen wurden.`;
      },
    },
    photos: {
      title: (album) => `Fotos zu „${album}“ hinzufügen`,
      fromComputer: "Vom Computer wählen",
      upload: (count) => `${String(count)} hochladen und hinzufügen`,
      clear: "Liste leeren",
      files: "Dateien zum Hochladen",
      loading: "Fotos werden geladen",
      loadFailed: "Die Fotos konnten nicht geladen werden",
      none: `Noch keine Fotos in ${say("deiner", "Ihrer")} Mediathek`,
      noneMeaning:
        "Hochgeladene Fotos können zu diesem Album hinzugefügt werden.",
      grid: say("Deine Fotos", "Ihre Fotos"),
      moreFailed: "Weitere Fotos konnten nicht geladen werden.",
      selected: (count) => `${String(count)} ausgewählt`,
    },
    review: {
      open: "Vorschläge des Assistenten prüfen",
      menu: "Weitere Albumaktionen",
      title: "Album prüfen",
      unavailable: `Vorschlag nicht verfügbar. Ein Assistent kann für zwei Minuten ein Album vorschlagen; vielleicht ist die Zeit abgelaufen oder ${say("du hast", "Sie haben")} keinen Zugriff mehr.`,
      album: "Album",
      albumId: "Album-ID",
      server: "Server",
      account: "Konto",
      household: "Haushalt",
      compare: `${say("Vergleiche", "Vergleichen Sie")} die Album-ID mit dem Vorschlag ${say("deines", "Ihres")} Assistenten. Beim Öffnen des Albums wird nichts heruntergeladen.`,
      checking: "Vorschlag wird geprüft",
      close: "Schließen",
      cancel: "Abbrechen",
      confirm: "Album öffnen",
    },
  };
}

export const addAlbumDe: AddAlbumTexts = words(false);
export const addAlbumDeFormal: AddAlbumTexts = words(true);
