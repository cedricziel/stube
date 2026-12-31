---
description: Kalender, Kontakte und Aufgaben aus Stube auf iPhone, iPad, Mac oder Android-Handy nutzen.
slug: handy-verbinden
---

# Ein Handy verbinden

[English](../calendar/README.md#connect-a-phone)

So kommen deine Kalender, Kontakte und Aufgabenlisten in die Apps, die auf deinem Gerät Kalender, Kontakte und Erinnerungen zeigen. Das geht mit iPhone, iPad, Mac und Android-Handys. Dein Server braucht HTTPS. Jede Person verbindet sich mit ihrem eigenen Konto. Für Fotos und Dateien gibt es eigene Apps von Stube.

Die Einrichtung hat noch niemand auf einem echten Gerät ausprobiert. Die Wörter auf deinem Gerät können anders sein. Klappt ein Schritt nicht, [verbinde das Gerät von Hand](#von-hand-verbinden).

## Vorher

- Hast du Kalender, Kontakte oder Aufgaben dieses Haushalts schon einmal von Hand auf dem Gerät hinzugefügt, dann entferne zuerst diese Konten. Sonst siehst du alles doppelt. Hat Stube das Gerät schon eingerichtet und fehlen nur die Aufgaben, lies [Aufgaben dazunehmen](#aufgaben-dazunehmen).
- **Android:** Du brauchst zusätzlich die App **DAVx5**. Installiere sie zuerst. Für Aufgaben installiere außerdem **Tasks.org**. DAVx5 gleicht deine Listen ab, und Tasks.org zeigt sie an.

## Das Gerät einrichten

### Die Einrichtung öffnen

Nimm das Gerät, das du verbinden willst. Auf iPhone, iPad und Mac nimm Stube Hub oder im Web **Safari**.

1. Öffne **Kalender**, **Kontakte** oder **Aufgaben**.
2. Wähle **Handy verbinden**. Du findest es unter **Weitere Aktionen**. Bei den Aufgaben in Hub steht es unter den Aufgaben.
3. Wähle **Dieses Gerät einrichten**.
4. Prüfe den **Name des Geräts** und die Apps. Alle Apps, die in deinem Haushalt eingeschaltet sind, sind ausgewählt. Wähle **Weiter**. Der Server bittet dich vielleicht zuerst, dich noch einmal anzumelden.

Hub macht dann in deinem Standardbrowser weiter. Auf iPhone, iPad und Mac muss das Safari sein.

Ist der Name schon verbunden, steht dort **Ersetzen und weiter**. Die neue Verbindung ersetzt die alte, sobald das Gerät sie verwendet. Eine Verbindung, die auch eine App öffnet, die du nicht ausgewählt hast, bleibt bestehen. Du kannst sie unter **Verbundene Handys** trennen.

### Vom Computer aus: mit einem Code

So richtest du ein Handy oder Tablet ein:

1. Öffne im Web auf dem Computer **Handy verbinden** wie oben.
2. Wähle **Anderes Gerät einrichten**.
3. Gib dem Gerät einen Namen und wähle **Code anzeigen**.
4. Scanne den Code mit der Kamera des Geräts. Auf iPhone und iPad öffne ihn in Safari. Auf Android installiere vorher DAVx5.
5. Mach auf dem Gerät mit dem nächsten Abschnitt weiter.

Der Code funktioniert einmal und 10 Minuten lang. Zeig ihn niemandem, denn er verbindet ein Gerät mit deinem Konto.

### iPhone, iPad oder Mac

1. Die Seite nennt Server, Konto und Gerät. **Prüfe, dass das dein Konto ist.** Mit dem Link von jemand anderem landet bei dieser Person, was du auf dem Gerät in diese Apps einträgst.
2. Wähle **Einrichtungsdatei laden**. Der Link funktioniert einmal und 10 Minuten lang. Er endet auch, wenn du dich bei Stube abmeldest oder dein Passwort änderst. Kommt keine Datei an, wähle auf derselben Seite **Keine Datei angekommen**.
3. Installiere die Datei:
   - **iPhone oder iPad:** Öffne die **Einstellungen** und tippe auf das geladene Profil. Siehst du es nicht, öffne **Allgemein** und dann **VPN und Geräteverwaltung**. Tippe innerhalb von 8 Minuten auf **Installieren**, sonst löscht das Gerät die Datei.
   - **Mac:** Öffne die Datei, dann die **Systemeinstellungen**, **Allgemein** und **Geräteverwaltung**. Installiere das Profil. Lösche danach `stube.mobileconfig` aus **Downloads**. Die Datei enthält ein lesbares Passwort für die Apps, die du ausgewählt hast.

Das Gerät nennt die Datei „nicht signiert“, weil ein Server zu Hause kein Zertifikat hat, das Apple kennt. Prüfe, dass die Serveradresse darin deine ist.

Jede App bekommt ihr eigenes Konto auf dem Gerät. Deine Aufgabenlisten erscheinen in **Erinnerungen**.

### Android

1. Die Seite nennt Server, Konto und Gerät. **Prüfe, dass das dein Konto ist.** Wähle **Weiter mit DAVx5**.
2. Wähle **DAVx5 öffnen**. Server, Benutzername und Passwort sind schon ausgefüllt. Füge das Konto in DAVx5 fertig hinzu.
3. Wähle in DAVx5, was auf dem Gerät erscheinen soll:
   - unter CalDAV **Private**, **Household** und die Kalender, die du angelegt hast
   - unter CardDAV **Private** und **Household** und weitere Adressbücher, die du haben willst
4. Schließe die Seite. Ihr Knopf enthält ein Passwort für die ausgewählten Apps.

**Mit Aufgaben** hat die Seite zwei Knöpfe, einen für Kalender und Kontakte und einen für Aufgaben. Er heißt jeweils **DAVx5 öffnen für** mit den Namen der Apps. DAVx5 findet nämlich in jedem Konto nur eine Kalenderadresse. Nimm die Knöpfe nacheinander und gib dem zweiten Konto einen anderen Namen. Wähle im Konto für die Aufgaben unter CalDAV deine Listen und unter CardDAV nichts. Sonst siehst du deine Kontakte doppelt. Erscheinen die Listen nicht in Tasks.org, öffne die Einstellungen von DAVx5 und wähle Tasks.org unter **Aufgaben-App**.

Der Knopf öffnet nur DAVx5, deshalb bekommt keine andere App das Passwort. Ist DAVx5 nicht installiert, zeigt dein Browser die App vielleicht im App-Store. Installiere sie, geh zurück zur Seite und wähle den Knopf noch einmal. Ist DAVx5 installiert und nichts passiert, kann dein Browser Apps so nicht öffnen. Trenne dann das Gerät unter **Verbundene Handys** und [verbinde es von Hand](#von-hand-verbinden).

### Aufgaben dazunehmen

Hat Stube das Gerät schon ohne Aufgaben eingerichtet:

- **iPhone, iPad oder Mac:** Nimm denselben Gerätenamen und lass alle Apps ausgewählt. Die neue Datei ersetzt die alte. Eine Datei nur mit Aufgaben würde Kalender und Kontakte vom Gerät nehmen.
- **Android:** Wähle nur Aufgaben aus. Das Konto, das schon da ist, bleibt.

## Von Hand verbinden

Jede App hat ihr eigenes Passwort. Mach diese Schritte deshalb einzeln für Kalender, Kontakte und Aufgaben.

1. Öffne die App in Stube im Web oder in Hub und wähle **Handy verbinden**. Unter **Von Hand verbinden** steht die **Serveradresse** und der **Benutzername**. Die Adresse endet auf `/dav/calendar/`, `/dav/contacts/` oder `/dav/tasks/`.
2. Wähle **App-Passwort erstellen** und gib dem Handy einen Namen. Das Passwort öffnet nur diese App und ist nur einmal zu sehen. Der Server bittet dich vielleicht zuerst, dich noch einmal anzumelden. Erstelle für jedes Handy ein eigenes Passwort.
3. Füge auf dem Gerät ein Konto hinzu:

| Gerät | Kalender | Kontakte | Aufgaben |
| --- | --- | --- | --- |
| iPhone | **Einstellungen → Apps → Kalender → Kalender-Accounts → Account hinzufügen → Anderen Account hinzufügen → CalDAV-Account** | **Einstellungen → Apps → Kontakte → Kontakteaccounts → Account hinzufügen → Anderen Account hinzufügen → CardDAV-Account hinzufügen** | **Einstellungen → Apps → Erinnerungen → Erinnerungen-Accounts → Account hinzufügen → Andere → CalDAV-Account** |
| Mac | **Systemeinstellungen → Internetaccounts → Account hinzufügen → Anderen Account hinzufügen → CalDAV-Account** | wie links, aber **CardDAV-Account** | wie bei Kalender |
| Android | eine App, die CalDAV abgleicht | eine App, die CardDAV abgleicht | **DAVx5** und **Tasks.org** |

Vor iOS 18 beginnst du bei **Einstellungen → Kalender → Accounts** oder **Einstellungen → Kontakte → Accounts**. Fragt der Mac nach dem Accounttyp, wähle **Manuell**. Android kann CalDAV und CardDAV nicht von selbst und braucht dafür eine zusätzliche App.

4. Gib Serveradresse, Benutzername und App-Passwort ein. Wähle aus, was erscheinen soll: bei Kalendern **Private**, **Household** und deine angelegten Kalender, bei Kontakten **Private** und **Household**, bei Aufgaben deine Listen. Schalte bei Aufgaben auf iPhone und Mac **Erinnerungen** ein.
5. Lehne ab, wenn das Gerät vorhandene Kalender, Kontakte oder Erinnerungen zusammenführen oder hochladen will. Lass bei Kalendern deinen persönlichen Kalender als Standard.

## Private und Household

Auf dem Gerät heißen die beiden Sammlungen **Private** und **Household**. In Stube heißen sie auf Deutsch **Privat** und **Haushalt**.

- Was in **Private** steht, siehst nur du.
- Was in **Household** steht, sehen und ändern alle im Haushalt außer Gästen.
- Als Gast siehst du kein **Household**. **Private** siehst du dann nur, wenn du vorher Mitglied warst.

### Neue Termine

Dein Gerät zeigt **Private**, **Household** und jeden Kalender, den du angelegt hast. Die angelegten siehst nur du. Prüfe, in welchen Kalender die App neue Termine schreibt. Vielleicht wählt sie **Household**.

Du kannst in diesen Kalendern auf dem Gerät Termine hinzufügen, ändern und löschen. Du kannst auch eine andere Farbe wählen. Stube nimmt die nächste seiner acht Farben und zeigt sie dir überall. Für andere ändert sich nichts. Kalender hinzufügen, umbenennen oder löschen kannst du nur in Stube.

### Neue Kontakte

Das Gerät entscheidet, wo es einen neuen Kontakt speichert. Vielleicht wählt es **Household**, und dann sehen ihn alle im Haushalt außer Gästen. Speichere deshalb einen Testkontakt auf dem Gerät und suche ihn in Stube. Seine Seite zeigt, ob er in **Privat** oder **Haushalt** steht.

Auf dem iPhone legst du unter **Einstellungen → Apps → Kontakte → Standardaccount** fest, wohin neue Kontakte kommen. Kannst du dort nicht **Private** wählen, lege private Kontakte in Stube an.

### Aufgaben

Auf dem Gerät hat jede Liste denselben Namen wie in Stube. Du kannst Aufgaben abhaken, hinzufügen und ändern. Listen hinzufügen, umbenennen oder löschen kannst du nur in Stube. Wöchentliche Aufgaben verhalten sich in anderen Apps besonders. Das steht in [Use your lists in the app for reminders](../household-tasks.md#use-your-lists-in-the-app-for-reminders) (auf Englisch).

### Etwas fehlt auf dem Gerät

Hast du das Gerät verbunden, bevor es in Stube private Kalender und Adressbücher gab, funktioniert **Household** weiter, und **Private** erscheint vielleicht von selbst. Wenn nicht, entferne das Konto vom Gerät und richte es neu ein. Was in Stube gespeichert ist, kommt zurück. Mach dasselbe, wenn ein Kalender, den du angelegt hast, nicht erscheint. In DAVx5 öffnest du stattdessen das Konto, lädst die Liste der Kalender neu und wählst den neuen aus.

## Verbindung entfernen

- **iPhone, iPad oder Mac:** Entferne das Profil dort, wo du es installiert hast. Seine Konten und ihre Daten verschwinden damit vom Gerät.
- **Android:** Entferne das Konto in DAVx5.

Hast du das Gerät nicht mehr, etwa weil du dein Handy verloren hast, wähle in Stube unter **Handy verbinden** bei **Verbundene Handys** die Schaltfläche **Trennen**. Die Liste zeigt jedes Passwort und wann es zuletzt verwendet wurde. Stube fragt zuerst nach und nennt andere Apps, die das Passwort auch öffnet. Das Gerät bekommt dann nichts Neues mehr. Was es schon geladen hat, bleibt darauf, bis das Profil oder Konto entfernt wird.

Kann eine ältere Version von Hub die Seite nicht öffnen, nimm im Web **Einstellungen** und dann **App-Passwörter und Token**.
