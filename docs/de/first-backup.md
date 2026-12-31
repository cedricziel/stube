---
description: Die Fotos und Videos deines Handys zum ersten Mal sichern.
slug: erste-sicherung
---

# Die erste Sicherung deiner Fotos

Stube Photos sichert die Fotos und Videos deines Handys auf deinem Stube-Server. Auf deinem Handy wird dabei nichts geändert oder gelöscht.

## Was du brauchst

- Die App **Stube Photos** auf deinem iPhone oder Android-Handy, angemeldet bei deinem Stube. [Einem Haushalt beitreten](join-a-household.md) zeigt, wie das geht.
- Am besten WLAN und ein Ladegerät in der Nähe. Die erste Sicherung kann lange dauern.

## Sicherung einrichten

Wenn du dich zum ersten Mal auf einem Handy anmeldest, bietet die App das Einrichten an. Mit **Nicht jetzt** kommst du direkt zu deinen Fotos. Später tippst du auf dein Profilbild, dann auf **Fotosicherung** und wählst **Sicherung einrichten**.

1. Wähle **Zugriff erlauben** und erlaube den Zugriff auf deine Fotos und Videos. Android fragt vielleicht auch nach dem Aufnahmeort. Erlaube auch das, sonst werden nur deine Videos gesichert und die Fotos warten. [Wonach die Apps fragen und warum](app-permissions.md) erklärt die Fragen.

   ![Die Android-Version der Seite Sichere deine Fotos und Videos mit den Schaltflächen Zugriff erlauben und Nicht jetzt](../images/joining/de/photo-access.png)

2. Prüfe den Namen deines Geräts. So heißt der Ordner, in dem deine Fotos bei Stube liegen. Jedes Handy braucht einen eigenen Namen.
3. Unter **Was gesichert wird** ist **Alle Fotos** gewählt. Mit **Ausgewählte Alben** sicherst du nur die Alben, die du ankreuzt.
4. Unter **Ab wann gesichert wird** bedeutet **Von Anfang an** alle Fotos und Videos. Mit **Ab heute** bleiben die älteren auf dem Handy.
5. Unter **Netzwerk** ist **Nur WLAN** gewählt. Du kannst auch mobile Daten erlauben.
6. Unter **Akku und Videos** legst du fest, ob **Im Energiesparmodus anhalten** gilt (auf dem iPhone heißt der Schalter **Im Stromsparmodus anhalten**), ob die Sicherung nur beim Laden läuft und ob Videos dazugehören.
7. **Automatisch weiter sichern** ist eingeschaltet. Neue Fotos werden dann von selbst gesichert. Dein Handy entscheidet, wann, und das kann Stunden dauern.
8. Wähle **Sicherung einrichten**. Die erste Sicherung beginnt.

![Die Seite Sicherung einrichten mit dem Namen des Geräts, den Einstellungen und der Schaltfläche Sicherung einrichten](../images/joining/de/backup-setup.png)

Die Bilder zeigen die Android-Version. Auf dem iPhone können einzelne Wörter abweichen.

## Während die Sicherung läuft

Die Seite **Sicherung** zeigt, wie weit sie ist.

- **Android.** Die Sicherung läuft weiter, wenn du eine andere App öffnest oder der Bildschirm ausgeht. Schließt du Stube Photos in der Liste der letzten Apps, hört sie auf.
- **iPhone.** Ab iOS 26 läuft sie weiter, wenn du Stube Photos verlässt und das iPhone es erlaubt. Sonst hört sie auf, wenn du die App verlässt oder das iPhone sich sperrt. Öffne dann die Seite **Sicherung** und wähle **Jetzt sichern**. Was schon gesendet ist, wird nicht noch einmal gesendet.

Steht dort **Wartet auf Stube**, ist dein Server gerade nicht erreichbar. Die App wartet eine Weile und macht dann von selbst weiter. Hört sie auf, wähle später **Jetzt sichern**.

Auf einem echten iPhone läuft die Sicherung, aber noch nicht jeder Fall wurde dort ausprobiert. Auf einem echten Android-Handy wurde sie noch nicht ausprobiert. Lösche deshalb nichts von deinem Handy, nur weil es gesichert ist.

## Prüfen, ob alles gesichert ist

Fertig bist du, wenn auf der Seite **Sicherung** **Alle Fotos und Videos sind gesichert** steht.

![Die Seite Sicherung mit dem Hinweis Alle Fotos und Videos sind gesichert und der Zeit der letzten Sicherung](../images/joining/de/backup-idle.png)

Wenn du nur ausgewählte Alben oder keine Videos sicherst, sagt die Seite, was gesichert ist und was nicht dazugehört.

Konnte etwas nicht gelesen oder gesichert werden, steht es in einer Liste auf derselben Seite. Liegt ein Foto nur in iCloud, öffne es einmal in der Foto-App des iPhones, damit es geladen wird. Wähle dann **Jetzt sichern**. Was unter **Zu groß für Stube** steht, bleibt nur auf dem Handy.

## Bescheid bekommen, wenn die Sicherung hängt

Unter **Automatisch weiter sichern** kannst du auf der Seite **Sicherung** den Schalter **Melden, wenn die Sicherung hängt** einschalten. Er ist zuerst ausgeschaltet. Dein Handy fragt dann vielleicht, ob Stube Photos Mitteilungen senden darf. Warten Fotos einen Tag lang und wird nichts gesichert, bekommst du die Mitteilung **Die Sicherung hängt**. Sie enthält keine Dateinamen und keine Anzahl.

Sagst du Nein, läuft die Sicherung trotzdem, und der Schalter bleibt aus. [Mitteilungen](app-permissions.md#mitteilungen) erklärt, wie du das später änderst.

## Mehr

Alles Weitere, etwa Handy-Alben in Stube anlegen oder die Sicherung ausschalten, steht in [Photos getting started](../photos-getting-started.md#set-up-backup) (auf Englisch).

<!-- contributors -->

The pictures are real-widget renders of Stube Photos. To make them again, run this from `clients/apps/photos`:

```sh
for screen in photo-access backup-setup:393x1400 backup-idle; do
  size=393x852
  case $screen in *:*) size=${screen#*:} screen=${screen%:*} ;; esac
  PHOTOS_SCREEN_EXPORT_DIR="$PWD/../../../docs/images/joining/de" \
    flutter test test/screen_export_test.dart --dart-define=PHOTOS_SCREEN=$screen \
    --dart-define=PHOTOS_SCREEN_SIZE=$size --dart-define=PHOTOS_SCREEN_GERMAN=true
done
```

<!-- /contributors -->
