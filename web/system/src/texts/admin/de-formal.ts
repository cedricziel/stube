import { deFormal as shared } from "../de-formal.ts";
import { de } from "./de.ts";
import type { AdminTexts } from "./index.ts";

/** German with "Sie": only the texts that differ from `de.ts`. */
export const deFormal: AdminTexts = {
  ...de,
  common: shared.common,
  roles: shared.roles,
  admin: {
    ...de.admin,
    intros: {
      ...de.admin.intros,
      apps: "Wählen Sie aus, welche Apps dieser Haushalt nutzt.",
      search:
        "Legen Sie fest, wie die Suche Texte liest, oder bauen Sie ihren Index neu auf.",
      storage:
        "Sehen Sie, wie viel Platz jede Person belegt, und legen Sie Grenzen fest.",
      invitations: "Laden Sie jemanden mit einem Link in diesen Haushalt ein.",
    },
  },
  invitations: {
    ...de.invitations,
    once: "Der Link ist nur jetzt zu sehen. Schicken Sie ihn der Person, die Sie einladen.",
    copyFailed:
      "Der Link konnte nicht kopiert werden. Markieren Sie ihn und kopieren Sie ihn.",
  },
  recoveryLinks: {
    ...de.recoveryLinks,
    intro:
      "Wenn sich jemand nicht mehr anmelden kann, erstellen Sie einen Link zur Wiederherstellung und geben Sie ihn der Person vertraulich.",
    runsServer:
      "Betreibt diesen Server. Erstellen Sie den Link auf dem Server selbst.",
    madeAdvice: (until, person) =>
      `Funktioniert einmal und gilt bis ${until}. Wer ihn öffnet, kann das Konto übernehmen. Geben Sie ihn deshalb nur an ${person}.`,
    copyFailed:
      "Der Link konnte nicht kopiert werden. Markieren Sie ihn und kopieren Sie ihn.",
  },
  apps: {
    ...de.apps,
    deleteEffect:
      "Alles, was der Haushalt in dieser App gespeichert hat, wird endgültig gelöscht. Sichern Sie vorher, was Sie behalten möchten.",
    typeToConfirm: (app) => `Geben Sie zur Bestätigung ${app} ein`,
  },
  data: {
    ...de.data,
    exportAdvice:
      "Ein ZIP-Archiv mit den Kalendern, Kontakten, Aufgaben und Abläufen, die dem Haushalt gehören. Es ist ohne Stube lesbar. Sie können es 7 Tage lang herunterladen.",
    exportInstead:
      "Jedes Mitglied muss die eigenen Dateien selbst sichern: Öffnen Sie Dateien, gehen Sie zu „Eigene Dateien“ und wählen Sie Details und dann „Als ZIP herunterladen“. In diesem ZIP sind auch Notizen, Fotos und Musik. Machen Sie dasselbe für jeden geteilten Bereich. Öffnen Sie jede Tabelle und exportieren Sie sie.",
    deleteEffect:
      "Löscht den Haushalt und alles darin, für alle Mitglieder. Sichern Sie vorher, was Sie behalten möchten.",
    typeToConfirm: (household) => `Geben Sie zur Bestätigung ${household} ein`,
  },
  storage: {
    ...de.storage,
    invalid: (example) =>
      `Geben Sie eine Zahl in Gigabyte ein, etwa 50 oder ${example}.`,
  },
  search: {
    ...de.search,
    languageAdvice:
      "„Automatisch“ findet deutsche und englische Wortformen und Umlaute in jeder Schreibweise. Eine einzelne Sprache findet nur ihre eigenen Wortformen. Wenn Sie sie ändern, wird der Suchindex neu aufgebaut.",
    failed:
      "Der Suchindex konnte nicht neu aufgebaut werden. Versuchen Sie es später noch einmal.",
    photos: {
      ...de.search.photos,
      about:
        "Ihr Server liest, was auf den Fotos ist. So findet eine Suche nach „Hund“ Fotos von Hunden. Fotos und Suchtexte bleiben auf diesem Server.",
      offDetail:
        "Stube löscht, was es in den Fotos dieses Haushalts gelesen hat. Die Fotos bleiben, und Namen, Orte und Daten finden sie weiterhin. Wenn Sie es wieder einschalten, liest Stube alle Fotos neu. Das kann Stunden dauern.",
    },
    faces: {
      ...de.search.faces,
      onDetail:
        "Stube sucht in allen Fotos dieses Haushalts nach Gesichtern, auch in denen anderer Mitglieder, und speichert, wie jedes Gesicht aussieht. Fragen Sie vorher die Menschen auf Ihren Fotos. Alles bleibt auf diesem Server. Mitglieder sehen nur Personen auf Fotos, die sie sehen dürfen, und Gäste sehen niemanden. Sie können es jederzeit ausschalten und alles davon löschen.",
      deleteDetail:
        "Stube löscht alle Gesichter, Personen und Namen dieses Haushalts. Das lässt sich nicht rückgängig machen. Ihre Fotos bleiben, wie sie sind.",
    },
  },
  providers: {
    ...de.providers,
    added: (provider) =>
      `${provider} wurde hinzugefügt. Verknüpfen Sie Ihr eigenes Konto unter „Kontosicherheit“.`,
    redirect: "Tragen Sie diese Weiterleitungs-URL beim Anbieter ein:",
    redirectCopyFailed:
      "Kopieren ging nicht. Markieren Sie stattdessen die Weiterleitungs-URL.",
    keepSecret: "Lassen Sie das Feld leer, um das bisherige zu behalten.",
  },
  modules: {
    ...de.modules,
    restart:
      "Starten Sie Stube neu, um die Änderung abzuschließen. Bis dahin bleibt alles, wie es war.",
    states: {
      ...de.modules.states,
      kept: "Läuft nicht. Bleibt hier, damit Sie zu dieser Version zurückkehren können.",
    },
    notRunning: {
      ...de.modules.notRunning,
      damaged:
        "Läuft nicht, weil die gespeicherten Dateien beschädigt sind. Fügen Sie dieselbe Version noch einmal hinzu oder geben Sie eine andere frei.",
      "folder-unreadable":
        "Läuft nicht, weil Stube den Modulordner des Servers nicht lesen konnte. Prüfen Sie den Ordner und starten Sie dann neu.",
      "cannot-run":
        "Läuft nicht, weil es nicht zu dieser Version von Stube passt. Suchen Sie nach einer neueren Version.",
    },
    failures: {
      ...de.modules.failures,
      "github-unreachable":
        "GitHub hat nicht geantwortet. Prüfen Sie die Internetverbindung des Servers, verwerfen Sie diesen Eintrag und versuchen Sie es noch einmal.",
      "github-busy":
        "GitHub möchte gerade weniger Anfragen. Verwerfen Sie diesen Eintrag und versuchen Sie es in einer Stunde noch einmal.",
      "release-changeable":
        "Der Autor könnte dieses Release noch ändern. Bitten Sie ihn, im Repository unveränderliche Releases einzuschalten und die Version noch einmal zu veröffentlichen.",
      "check-interrupted":
        "Stube wurde beendet, während es diese Version prüfte. Verwerfen Sie diesen Eintrag, bevor Sie es noch einmal versuchen.",
    },
    addAdvice:
      "Stube holt die Version und prüft sie. Sie läuft erst, wenn Sie sie freigeben.",
    trust:
      "Installieren Sie ein Modul nur, wenn Sie seinem Autor vertrauen. Stube begrenzt, was es erreicht. Alle Einträge unter seiner ID kann es aber verwenden.",
    lost: (running, approved) =>
      `Version ${running} läuft noch, und ${approved} ist noch nicht gestartet. Wenn Sie diese Version jetzt freigeben, können Sie nur noch zu ${approved} zurückkehren. Um erst zu sehen, ob ${approved} funktioniert, brechen Sie ab und starten Sie Stube neu.`,
    lostAfterStop: (running, stopped) =>
      `Version ${running} läuft noch, wird mit dieser Freigabe aber gelöscht. Zurückkehren können Sie dann nur noch zu ${stopped}, die beendet wurde. Um ${running} zu behalten, brechen Sie ab und kehren Sie zuerst zu ihr zurück.`,
    stopEffect:
      "Es endet beim nächsten Neustart. Die Einträge bleiben, aber niemand kann sie lesen oder exportieren, bis das Modul wieder läuft. Sie können es hier ohne Download wieder starten.",
  },
  serverFolders: {
    ...de.serverFolders,
    intro:
      "Wählen Sie, welche Haushalte einen Ordner in Dateien zeigen dürfen. Haushaltsleitung und Admins binden ihn dann dort unter „Mounts“ ein. Stube ändert die Dateien darin nie.",
    missing:
      "Dieser Ordner war beim Start von Stube nicht da. Prüfen Sie die Festplatte.",
    unreadable:
      "Stube konnte diesen Ordner beim Start nicht lesen. Prüfen Sie die Festplatte.",
    overlaps:
      "Stube öffnet diesen Ordner nicht, weil er sich mit dem Ordner überschneidet, in dem Stube seine eigenen Daten speichert. Tragen Sie in der Einstellungsdatei einen anderen Ordner ein und starten Sie Stube dann neu.",
    effect:
      "Ein Haushalt, den Sie abwählen, kann den Ordner nicht mehr verwenden. Die Dateien auf der Festplatte bleiben.",
    noneYet: "Noch wird kein Ordner angeboten. Fügen Sie den ersten hinzu.",
    addedOverlaps:
      "Stube öffnet diesen Ordner nicht, weil er sich mit dem Ordner überschneidet, in dem Stube seine eigenen Daten speichert. Entfernen Sie ihn hier und fügen Sie einen anderen hinzu.",
    restored:
      "Der Server wurde aus einem Backup wiederhergestellt. Prüfen Sie, ob das noch der richtige Ordner ist. Bis dahin kann ihn niemand verwenden.",
    missingNow: "Dieser Ordner ist gerade nicht da. Prüfen Sie die Festplatte.",
    unreadableNow:
      "Stube kann diesen Ordner gerade nicht lesen. Prüfen Sie die Festplatte.",
    changedMeanwhile:
      "Jemand hat inzwischen etwas geändert. Sie sehen jetzt den aktuellen Stand. Prüfen Sie ihn und versuchen Sie es noch einmal.",
    addedAgain:
      "Wenn Sie denselben Ordner später wieder hinzufügen, gilt er als neu. Haushalte müssen ihn wieder einbinden. Frühere Freigaben und Links kommen nicht zurück.",
    adding: {
      ...de.serverFolders.adding,
      intro:
        "Wählen Sie einen Ordner auf den Festplatten des Servers. Stube zeigt, was darin ist, und ändert es nie.",
    },
  },
  backups: {
    ...de.backups,
    noneAdvice:
      "Prüfen Sie, ob geplante Backups eingeschaltet sind und ein getrennter Speicher angeschlossen ist.",
    stopped:
      "Es werden keine Backups mehr gemacht. Prüfen Sie den Zeitplan und schließen Sie den bisherigen Speicher wieder an.",
    full: "Das Ziel für Backups ist voll. Schaffen Sie dort Platz oder wählen Sie ein anderes Ziel.",
    failedAdvice:
      "Sehen Sie im Protokoll des Backup-Dienstes nach und schließen Sie den bisherigen Speicher vor dem nächsten Versuch wieder an.",
    recover: "So stellen Sie Stube wieder her",
    recoverSteps: [
      "Auch wenn ein Backup als gelungen verzeichnet ist, kann die Kopie inzwischen fehlen. Lassen Sie den alten Server ausgeschaltet. Wer den Server betreibt, prüft zuerst auf einem leeren Ersatzserver eine vertrauenswürdige Kopie vollständig und stellt sie dann mit dem getrennt aufbewahrten Schlüssel wieder her. Wenn einer der Schritte fehlschlägt, bleibt der Ersatzserver vom Netz.",
      "Spätere Änderungen gehen verloren. Schließen Sie externe Medien getrennt wieder an. Prüfen Sie Mitglieder, Freigaben und Anmeldungen. Widerrufen Sie wiederhergestellte Sitzungen und App-Passwörter, die nicht mehr gelten sollen, bevor Sie den Zugang wieder öffnen.",
    ],
  },
};
