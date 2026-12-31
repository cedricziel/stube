---
description: Was die Stube-Apps auf dem Handy fragen und was passiert, wenn du Nein sagst.
slug: berechtigungen
---

# Wonach die Apps fragen und warum

[English](../app-permissions.md)

Auf dieser Seite geht es um iPhones und Android-Handys und um die Apps **Stube Photos** und **Stube Hub**.

Wenn Stube neu für dich ist, fang mit [Einem Haushalt beitreten](join-a-household.md) an.

## Fotos und Videos

Das gilt für Stube Photos.

**Wann.** Wenn du die Sicherung einrichtest und **Zugriff erlauben** wählst. Die App bietet das an, wenn du dich zum ersten Mal auf einem Handy anmeldest, oder du startest es auf der Seite **Sicherung**.

**Warum.** Die App liest deine Fotos und Videos, um sie auf deinem Stube-Server zu sichern. Du kannst auch nur einige erlauben. Dann werden nur diese gesichert.

![Die Android-Version der Seite Sichere deine Fotos und Videos mit den Schaltflächen Zugriff erlauben und Nicht jetzt](../images/joining/de/photo-access.png)

Das Bild zeigt die Android-Version dieser Seite.

**Was Stube nicht tut.** Die Fotos und Videos auf deinem Handy werden nie geändert oder gelöscht.

**Wenn du Nein sagst.** Die App kann deine Fotos und Videos nicht sichern. Du kannst **Nicht jetzt** wählen und die Sicherung später einrichten.

![Die Seite, die sagt, dass der Zugriff auf Fotos und Videos aus ist, mit den Schaltflächen Einstellungen öffnen, Erneut prüfen und Nicht jetzt](../images/joining/de/photo-access-off.png)

**Später ändern.** Wähle auf der Seite oben **Einstellungen öffnen**. Erlaube den Zugriff, kehre zur App zurück und wähle **Erneut prüfen**. Du kannst auch die Einstellungen deines Handys öffnen und dort **Stube Photos** suchen.

## Aufnahmeort in Fotos

Das gilt nur für Stube Photos auf Android.

**Wann.** Android fragt vielleicht danach, wenn du den Zugriff auf deine Fotos erlaubst.

**Warum.** Viele Fotos enthalten den Ort, an dem sie aufgenommen wurden. Die App braucht diesen Zugriff, um jedes Foto genau so zu sichern, wie es ist.

**Was Stube nicht tut.** Es geht nicht darum, wo dein Handy gerade ist. Danach fragt die App nicht.

**Wenn du Nein sagst.** Deine Fotos warten und werden nicht gesichert. Nur deine Videos werden gesichert.

**Später ändern.** Öffne die Einstellungen deines Handys. Erlaube Stube Photos, deine Fotos und ihren Aufnahmeort zu verwenden. Wähle dann in der App **Jetzt sichern**.

## Mitteilungen

Das gilt für Stube Photos auf dem iPhone und auf Android.

**Wann.** Ein Android-Handy ab Android 13 fragt, wenn eine Sicherung beginnt. Ein iPhone oder ein Android-Handy fragt vielleicht auch, wenn du auf der Seite **Sicherung** den Schalter **Melden, wenn die Sicherung hängt** einschaltest. Den Schalter gibt es, solange **Automatisch weiter sichern** eingeschaltet ist.

**Warum.** Auf Android zeigt eine Mitteilung, wie viele Fotos und Videos noch fehlen oder worauf die Sicherung wartet. Ist **Melden, wenn die Sicherung hängt** eingeschaltet, sagt dir dein Handy Bescheid, wenn Fotos einen Tag lang warten und nichts gesichert wird. Diese Mitteilung heißt **Die Sicherung hängt** und enthält keine Dateinamen und keine Anzahl.

**Wenn du Nein sagst.** Die Sicherung läuft trotzdem. Du siehst nur diese Mitteilungen nicht. Der Schalter bleibt aus, und die App sagt **Mitteilungen sind für Stube Photos ausgeschaltet.**

**Später ändern.** Wähle unter diesem Satz **Einstellungen öffnen**, oder öffne die Einstellungen deines Handys und suche **Stube Photos**. Erlaube die Mitteilungen. Schalte dann **Melden, wenn die Sicherung hängt** ein, wenn du das möchtest.

## Ein Bild auf dem iPhone speichern

Das gilt für Stube Photos und Stube Hub auf dem iPhone.

**Wann.** Wenn du zum ersten Mal ein Bild aus Stube auf deinem iPhone speicherst. Wähle in Stube Photos **Auf diesem iPhone speichern**. Wähle in Stube Hub **Kopie senden** und dann die Auswahl, die das Bild auf deinem iPhone speichert.

**Warum.** Die App braucht diesen Zugriff, um das Bild in deine Mediathek zu legen.

**Was Stube nicht tut.** Mit diesem Zugriff werden nur Bilder hinzugefügt. Die App liest damit deine Mediathek nicht.

**Wenn du Nein sagst.** Das Bild wird nicht in deiner Mediathek gespeichert.

**Später ändern.** Öffne die Einstellungen deines iPhones, suche die App und erlaube ihr, Fotos hinzuzufügen. Versuche es dann noch einmal.

## Wonach die Apps nicht fragen

Die Apps fragen nicht nach deiner Kamera, deinem Mikrofon, deinen Kontakten, deinem Kalender oder danach, wo dein Handy gerade ist.

Damit du deine Stube-Kalender und -Kontakte auf dem Handy siehst, füge dem Handy ein Konto hinzu. [Ein Handy verbinden](../calendar/README.md#connect-a-phone) erklärt, wie das geht (auf Englisch). Auf demselben Weg kommen [deine Aufgabenlisten](../household-tasks.md#use-your-lists-in-the-app-for-reminders) in die App für Erinnerungen (auf Englisch).

Wie du eine weitere Person einlädst, steht in [Jemanden in den Haushalt einladen](../invite-someone.md) (auf Englisch).

<!-- contributors -->

The two pictures are real-widget renders of Stube Photos. To make them again, run this from `clients/apps/photos`:

```sh
for screen in photo-access photo-access-off; do
  PHOTOS_SCREEN_EXPORT_DIR="$PWD/../../../docs/images/joining/de" \
    flutter test test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=$screen \
    --dart-define=PHOTOS_SCREEN_GERMAN=true
done
```

<!-- /contributors -->
