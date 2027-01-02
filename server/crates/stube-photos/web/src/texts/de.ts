import { linksDe } from "./links-de.ts";
import { mountedDe } from "./mounted-de.ts";
import { albumPhotosDe } from "./album-photos-de.ts";
import { addAlbumDe } from "./add-de.ts";
import { phonesDe } from "./phones-de.ts";
import { uploadDe } from "./upload-de.ts";
import { importDe } from "./import-de.ts";
import { albumPageDe } from "./album-de.ts";
import { mapDe } from "./map-de.ts";
import { peopleDe } from "./people-de.ts";
import { albumsDe } from "./albums-de.ts";
import type { PhotosTexts } from "./index.ts";

/** German with "du", in the words of the phone app. */
const things = (kind: "all" | "photo" | "video"): string =>
  kind === "video" ? "Videos" : "Fotos";

const photos = (count: number): string => (count === 1 ? "Foto" : "Fotos");
const items = (count: number): string => (count === 1 ? "Objekt" : "Objekte");

export const de: PhotosTexts = {
  locale: "de",
  failures: {
    "The timeline could not be loaded":
      "Die Mediathek konnte nicht geladen werden",
    "The albums could not be loaded": "Die Alben konnten nicht geladen werden",
    "The album could not be loaded": "Das Album konnte nicht geladen werden",
    "The album could not be created": "Das Album konnte nicht erstellt werden",
    "The album could not be saved": "Das Album konnte nicht gespeichert werden",
    "The album could not be deleted": "Das Album konnte nicht gelöscht werden",
    "Could not leave the album.": "Das Album konnte nicht verlassen werden.",
    "The photos could not be loaded": "Die Fotos konnten nicht geladen werden",
    "The photos could not be added":
      "Die Fotos konnten nicht hinzugefügt werden",
    "The photos could not be removed":
      "Die Fotos konnten nicht entfernt werden",
    "The map could not be loaded": "Die Karte konnte nicht geladen werden",
    "The people could not be loaded":
      "Die Personen konnten nicht geladen werden",
    "The person could not be loaded": "Die Person konnte nicht geladen werden",
    "The name could not be saved": "Der Name konnte nicht gespeichert werden",
    "The details could not be loaded": "Die Fotoinfos wurden nicht geladen",
    "The download could not be made":
      "Das Herunterladen konnte nicht vorbereitet werden",
    "The original could not be downloaded":
      "Das Original konnte nicht heruntergeladen werden",
    "The motion clip could not be downloaded":
      "Der Bewegungsclip konnte nicht heruntergeladen werden",
  },
  nav: {
    sections: "Bereiche in Fotos",
    timeline: "Mediathek",
    albums: "Alben",
    people: "Personen",
    map: "Karte",
  },
  sidebar: {
    favourites: "Favoriten",
    archive: "Archiv",
    newAlbum: "Neues Album",
    allAlbums: "Alle Alben",
    sharedWithMe: "Mit mir geteilt",
    albumsFailed: "Die Alben konnten nicht geladen werden.",
  },
  albumActions: {
    add: "Fotos hinzufügen",
    addShort: "Hinzufügen",
    edit: "Album bearbeiten",
    share: "Album teilen",
    shareShort: "Teilen",
    download: "Album herunterladen",
    leave: "Album verlassen",
  },
  albumMenu: {
    open: "Öffnen",
    actionsFor: (title) => `Aktionen für „${title}“`,
  },
  albums: albumsDe,
  people: peopleDe,
  map: mapDe,
  albumPhotos: albumPhotosDe,
  phones: phonesDe,
  imports: importDe,
  upload: uploadDe,
  mounted: mountedDe,
  links: linksDe,
  addAlbum: addAlbumDe,
  albumPage: albumPageDe,
  news: { spoken: "neu", album: "Neu", count: (count) => `${count} neu` },
  lazy: {
    loading: "Wird geladen",
    failed:
      "Dieser Teil konnte nicht geladen werden. Lade die Seite neu und versuche es noch einmal.",
    uploadsFailed:
      "Dieser Teil konnte nicht geladen werden, und deine Dateien sind noch nicht hochgeladen. Lade die Seite neu und füge sie dann noch einmal hinzu.",
    reload: "Neu laden",
    backToAlbums: "Zurück zu den Alben",
  },
  add: {
    added: (count) => `${String(count)} ${photos(count)} hinzugefügt.`,
    already: (count) =>
      `${String(count)} ${photos(count)} ${count === 1 ? "war" : "waren"} schon im Album.`,
    failed: (count) =>
      `${String(count)} ${photos(count)} ${count === 1 ? "konnte" : "konnten"} nicht hinzugefügt werden.`,
    nothing: "Keine Fotos hinzugefügt.",
    notAdded: "Die Fotos konnten nicht hinzugefügt werden.",
    notAllowed: "Zu diesem Album kannst du nichts hinzufügen.",
    full: "Das Album ist voll",
  },
  more: {
    retry: "Noch einmal versuchen",
    loading: "Weitere Fotos werden geladen",
  },
  timeline: {
    photos: "Fotos",
    skip: "Zu den Fotos springen",
    kinds: { all: "Alle", photo: "Fotos", video: "Videos" },
    mediaType: "Art",
    filter: "Filter",
    removeFilter: (name) => `${name} – Filter entfernen`,
    upload: "Hochladen",
    select: "Auswählen",
    loading: "Mediathek wird geladen",
    grid: "Fotos nach Datum",
    jumpToMonth: "Zu einem Monat",
    month: (month, count) => `${month} (${String(count)} ${items(count)})`,
    loadingMonth: (month) => `${month} wird geladen`,
    emptyMonth: "Keine Fotos in diesem Monat.",
    loadFailed: "Die Mediathek konnte nicht geladen werden",
    monthFailed: "Der Monat konnte nicht geladen werden",
    monthsUnread:
      "Einige Monate konnten nicht geladen werden; nichts wurde ausgewählt",
    importExported: "Exportierte Mediathek importieren",
    importFailed:
      "Der Import konnte nicht geöffnet werden. Versuche es noch einmal.",
  },
  selection: {
    toolbar: "Auswahl",
    leave: "Auswahl beenden",
    count: (count) => `${String(count)} ausgewählt`,
    cap: (cap) =>
      `Es lassen sich höchstens ${String(cap)} Fotos auf einmal auswählen.`,
    addCap: (cap) => `Wähle höchstens ${String(cap)} Fotos auf einmal aus`,
    more: "Mehr",
    month: (month) => `${month} auswählen`,
    select: "Auswählen",
    open: "Öffnen",
    addToAlbum: "Zu Album hinzufügen",
    notThisPerson: "Nicht diese Person",
    actions: {
      Favourite: "Zu Favoriten",
      Unfavourite: "Aus Favoriten entfernen",
      Archive: "Archivieren",
      Unarchive: "Aus dem Archiv holen",
    },
    photoActions: "Aktionen für das Foto",
    actionsFor: (count) => `Aktionen für ${String(count)} ${photos(count)}`,
    done: (flag, value, updated) => {
      const what = `${String(updated)} ${photos(updated)}`;
      if (flag === "favourite")
        return value
          ? `${what} als Favorit markiert`
          : `${what} aus den Favoriten entfernt`;
      return value ? `${what} archiviert` : `${what} aus dem Archiv geholt`;
    },
    missing: (count) =>
      `${String(count)} ${count === 1 ? "ist" : "sind"} nicht mehr verfügbar`,
    failed: (flag, value) => {
      const failed = "Die Fotos konnten nicht";
      if (flag === "favourite")
        return value
          ? `${failed} als Favorit markiert werden`
          : `${failed} aus den Favoriten entfernt werden`;
      return value
        ? `${failed} archiviert werden`
        : `${failed} aus dem Archiv geholt werden`;
    },
  },
  download: {
    label: "Herunterladen",
    nothing: "Es gibt nichts herunterzuladen.",
    starting: (coming) => `Wird heruntergeladen: ${coming}.`,
    notStarted: "Nicht gestartet? Versuche es noch einmal",
    tryAgain: "Noch einmal versuchen",
    gone: "Das ist nicht mehr verfügbar.",
    failed: "Das Herunterladen konnte nicht starten.",
    withoutClip:
      "Ohne den Bewegungsclip heruntergeladen, weil er nicht verfügbar ist.",
    close: "Meldung schließen",
    coming: (count, number, size) => `${number} ${items(count)}, etwa ${size}`,
  },
  asset: {
    from: (video, time) => `${video ? "Video" : "Foto"} vom ${time}`,
    fileFrom: (video, time) => `${video ? "Video" : "Foto"}, Datei vom ${time}`,
    favourite: "Favorit",
    previewUnavailable: "Keine Vorschau",
    previewUnavailableNamed: "keine Vorschau",
    previewPending: "Vorschau noch nicht fertig",
    fresh: "neu",
    mark: "Neu",
  },
  viewer: {
    photo: "Foto",
    position: (number, loaded) =>
      `Foto ${String(number)} von ${String(loaded)} geladenen`,
    addedBy: (name) => `Hinzugefügt von ${name}`,
    close: "Foto schließen",
    info: "Fotoinfos",
    faces: "Gesichter zeigen",
    hideFaces: "Gesichter ausblenden",
    facesFailed: "Die Personen auf diesem Foto konnten nicht geladen werden.",
    play: "Bewegung abspielen",
    zoom: "Vergrößern",
    zoomOut: "Verkleinern",
    zoomed: "Vergrößertes Foto, mit den Pfeiltasten verschieben",
    favourite: "Favorit",
    archive: "Archivieren",
    unarchive: "Aus dem Archiv holen",
    archived: "Archiviert",
    unarchived: "Aus dem Archiv geholt",
    addToAlbum: "Zu Album hinzufügen",
    shareLink: "Link teilen",
    setCover: "Als Albumcover verwenden",
    removeFromAlbum: "Aus Album entfernen",
    download: "Original herunterladen",
    downloadBoth: "Original und Bewegung herunterladen",
    previous: "Vorheriges Foto",
    next: "Nächstes Foto",
    motion: "Foto mit Bewegung",
    liveBadge: "LIVE",
    videoBadge: "Video",
    withoutClip:
      "Ohne den Bewegungsclip heruntergeladen, weil er nicht verfügbar ist",
    downloadFailed: "Das Original konnte nicht heruntergeladen werden",
    videoFailed: "Dieses Video lässt sich nicht abspielen",
    originalFailed:
      "Das Original lässt sich nicht anzeigen; du siehst die Vorschau",
    motionFailed: "Die Bewegung lässt sich nicht abspielen",
    favouriteFailed: "Der Favorit konnte nicht gespeichert werden",
    archiveFailed: "Das Foto konnte nicht archiviert werden",
    unarchiveFailed: "Das Foto konnte nicht aus dem Archiv geholt werden",
  },
  details: {
    label: "Fotoinfos",
    close: "Fotoinfos schließen",
    loading: "Fotoinfos werden geladen",
    gone: "Die Fotoinfos sind nicht mehr verfügbar",
    failed: "Die Fotoinfos wurden nicht geladen",
    showInFiles: "In Dateien öffnen",
    filesFailed: "Diese Datei konnte nicht geöffnet werden.",
    date: "Datum",
    camera: "Kamera",
    lens: "Objektiv",
    settings: "Einstellungen",
    place: "Ort",
    coordinates: "Koordinaten",
    description: "Beschreibung",
    size: "Größe",
    file: "Datei",
    path: "Pfad",
    fileDay:
      "(kein Aufnahmedatum; an diesem Tag wurde die Datei hinzugefügt oder zuletzt geändert)",
    fileName: "(aus dem Dateinamen; Zeitzone unbekannt)",
    unknownZone: "(Zeitzone unbekannt)",
  },
  link: {
    loading: "Foto wird geladen",
    loadFailed: "Das Foto konnte nicht geladen werden",
    unavailable: "Dieses Foto ist nicht verfügbar",
    back: "Zurück zur Mediathek",
  },
  empty: {
    person: {
      title: "Diese Person gibt es hier nicht",
      description: "Zurzeit siehst du kein Foto von ihr.",
    },
    area: {
      title: "Keine Fotos an diesem Ort",
      description: "Keines der Fotos, die du siehst, wurde hier aufgenommen.",
    },
    timeline: (kind) => ({
      title: `Noch keine ${things(kind)}`,
      description: `Hier erscheinen die ${things(kind)} aus der Mediathek des Haushalts.`,
    }),
    favourites: (kind) => ({
      title:
        kind === "all"
          ? "Noch keine Favoriten"
          : `Keine ${things(kind)} unter den Favoriten`,
      description: `Markiere ein ${kind === "video" ? "Video" : "Foto"} als Favorit, dann erscheint es hier.`,
    }),
    archive: (kind) => ({
      title:
        kind === "all"
          ? "Nichts archiviert"
          : `Keine ${things(kind)} im Archiv`,
      description: `Hier erscheinen archivierte ${things(kind)}.`,
    }),
  },
};
