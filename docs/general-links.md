---
description: Open a folder from another app, or continue a Hub page on another Apple device.
slug: file-links
---

# Open a Files link in Hub from another app

Another app or a shortcut can send a Files folder or file to Hub. This is for links that something else builds, such as a Shortcuts automation on an iPhone or a shortcut on an Android phone. If you have the link yourself, paste it in **Settings → Open a link** (see [Your apps in Hub](general-modules.md#open-a-files-link)).

An iPhone and an Android phone read the link in the same way and apply the same checks. They differ in one thing: an iPhone opens the folder or file once the checks pass, and an Android phone first shows the address and waits until you choose **Open**.

If you build Hub yourself, a tapped link to your server can open Hub on an iPhone too: see [Tap a link to your server](#tap-a-link-to-your-server-self-built-hub).

## Copy a shortcut in Hub

In Files, select a folder or file and choose **Details → Copy link**. On your phone, paste it into **Settings → Open a link** in Hub and choose **Copy shortcut link**. Hub encodes the address for you. Copying neither opens the item nor gives anyone access.

## The link

```text
dev.stube.general:/open?url=<web address, percent-encoded>
```

The web address is the one Files shows in the browser for the folder or file, `https://<your server>/app/files/folder/<id>` or `…/file/<id>`. Percent-encode all of it, including the `:` and `/`, so that it sits inside the link as one value.

Example for a folder on `home.example.org`. Change the server and the id:

```text
dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A0190aa00-0000-7000-8000-000000000001
```

The address of one of your Photos albums, `https://<your server>/app/photos/albums/<id>`, works the same way and opens the album in the **Photos** tab.

On an iPhone, the address of a page in another app works too. Examples are a note, a contact or a list in Tasks. Copy it from your browser's address bar and leave out everything from the `?` on. Only a task (`?task=…`) and the day of an appointment (`?day=…`) may stay. The app must be turned on for your household and have a tab in Hub.

Use exactly this form. Hub refuses `dev.stube.general://open?…`, a second `url`, any other parameter, a `#` part and a web address longer than 2048 characters. It accepts only letters, digits, `-`, `.`, `_`, `~` and `%XX` after `url=`, so an address that is not encoded, or that uses `+` for a space, is refused. Write the scheme in lower case: only an iPhone also accepts capitals, because it hands Hub the link as you wrote it.

To inspect a shortcut, paste the complete `dev.stube.general:/open?url=…` link into **Settings → Open a link**. Choose **Review shortcut** to see the decoded address. You can edit it, choose **Open**, or leave without opening it.

## Open it from Shortcuts (iPhone)

To jump to an app, go to **Settings → Modules** in Hub. Tap **…** beside the app and choose **Copy shortcut link**, then paste it into the **Open URLs** action in Shortcuts. The link is already encoded. Hub selects the matching tab in your current household and keeps your place if it’s already open. For an app that runs in the browser, choose **Open in browser** to continue.

To open a folder or file:

1. In Shortcuts, create a shortcut and add the **Open URLs** action.
2. Paste the shortcut link you copied in Hub into the action.
3. Run the shortcut. Hub opens, and the **Files** tab shows the folder or file. iOS may ask you to confirm that it opens Hub.

## Open it from a shortcut (Android)

For an app tab, open **Settings → Modules** in Hub, tap **…** beside the app and choose **Copy shortcut link**. Paste the result into a shortcut tool that can open a custom URL. No extra encoding is needed.

Start the link with a home-screen shortcut or another tool that opens a link. Hub shows the web address on the **Open a link** screen, makes no request and opens nothing until you choose **Open**. Sharing the plain web address from another app works the same way (see [Your apps in Hub](general-modules.md#open-a-link-shared-from-another-app-android)).

## What Hub checks

For an app address, Hub checks for an exact match in the current household’s enabled tabs. For a Files folder or file, Hub also checks access. On an iPhone, a page in another app opens if that app lists it as one of its pages, and the app itself says when you can't see what is on it. On iPhone these checks run immediately. On Android they run when you choose **Open**.

- You are signed in to Hub on the server named in the web address. A link to another server is not opened and nothing is sent to it.
- Your account may read Files in the household you are in, and the server offers that page to Hub.
- That household can see the folder or file. If not, Hub says it isn't available in the household, and Files stays where it was.

Hub never fetches or follows the web address, and the link never signs you in. Sign-in has its own, separate callback.

If Hub is closed, it starts and loads your household's apps first. A link that arrives while you are signed out is dropped at once, so signing in afterwards opens nothing; open it again. Signing out or switching households drops a link that Hub has not opened or shown yet. On an iPhone, opening a link twice in a row opens it once, a newer link replaces an older one that is still being checked, and a link that Hub could not use within a minute is dropped. On an Android phone, a newer link replaces the screen of an older one, and closing the screen opens nothing.

## Continue a page on another Apple device

You can start on a page in Hub on an iPhone, iPad or Mac and continue on another of them with Apple's Handoff.

Before you start, check that both devices:

- use the same Apple Account
- have Handoff, Wi-Fi and Bluetooth turned on
- are near each other
- have Hub signed in to the same server

Open the page in Hub, then continue on the other device:

- **Mac:** choose the Hub icon that appears in the Dock.
- **iPhone or iPad:** open the app switcher, then tap the Hub banner at the bottom of the screen.

A device without Hub opens the page in its browser.

Hub sends only the page's web address, without anything after `?`. It sends no title, content or sign-in. The receiving Hub checks access with its own account and active household. If the page is on another server, or isn't visible in that household, you get a message. If nobody is signed in, Hub drops the page.

Unsaved text, playback and scroll position stay behind. Home and Settings offer nothing to continue. A page without its own address opens the app's start page instead. Examples are a new form, an event open in Calendar and a photo opened from Photos search.

## Tap a link to your server (self-built Hub)

If you build and sign Hub yourself, tapping `https://<your server>/app/…` in Messages, Mail, Notes or another app opens Hub instead of the browser. This works only for a server whose own domain your build is associated with. The Hub in the App Store cannot be, so for it a tapped link always opens the browser.

### Set it up

Your server and your build both have to opt in. Do these steps once.

1. In `clients/apps/general/ios/Runner/Runner.entitlements`, add your server as a separate entry, such as `<string>applinks:home.example.org</string>`, to the associated domains. Keep both existing `$(APP_LINK_DOMAIN)` entries. Do not change `APP_LINK_DOMAIN`: sign-in keeps using it.
2. On the server, set `deep_links = true` in `[identity.app_links]` and serve the association file on your domain. The steps and the `curl` check are in **Publish iPhone app links for a self-built Hub** in [Your apps in Hub](general-modules.md).
3. Build, sign and install Hub. iOS reads the association file when it installs or updates the app, so reinstall after you change it.

### What a tapped link does

| The link | Hub |
| --- | --- |
| An exact address copied from **Settings → Modules** for an enabled tab on this server | Opens that tab where you left it. For a browser app, choose **Open in browser** to continue. |
| A Files folder or file of the server you are signed in to | Checks it like a pasted link, then shows it in the **Files** tab |
| Any other `/app/…` page: a nested page such as a Photos album, a Files place such as Trash, a link with extra parts, a link to another server, or a server whose Files Hub can't run | Hands the link to the browser, unchanged, so the page opens on the server the link names |
| A Files folder or file Hub may not open: no access, not visible in this household, Files off, offline, or your sign-in ended | Says so and leaves Files where it was. It does not send the link to the browser |

Hub claims only `https` links to a `/app/…` path, with no sign-in in the address and no port but 443; it leaves everything else to iOS. It never fetches the link or follows a redirect, and the link never signs you in. It never repeats the link in a message or a log, and it sends your sign-in only to your own server. When Hub starts, it waits up to a minute to restore your session and load your household’s apps. If you’re signed out, Hub discards the link immediately. Tap it again after signing in. Tapping the same link twice opens it once.

If iOS hands a link back to Hub right after Hub sent it to the browser, Hub ignores it for ten seconds, so a link cannot bounce between the two. Sign-in is not affected: it doesn’t use these links.

## Limits

- Any app on the phone can register or send the same `dev.stube.general` scheme, and neither iOS nor Android tells Hub who sent a link. That's why a link can only move Hub to an app or a page you could already open, and nothing in it is trusted. Opening another list or table this way clears text you haven't saved there. Android adds a review step for the same reason.
- A tapped link needs a domain that Hub's build is tied to. There is no link that works for every server, and the App Store build is not tied to a household's own domain.
- If iOS has been told to open a site in Safari (long-press the link, or the banner at the top of a page), it keeps doing so for that site, and Hub never sees those links.
- A tapped link opens only app tabs, Files folders and files, Photos albums and photos, and Music tracks in Hub. A tapped link to any other page opens in the browser.
- A link shared from another app, or a shortcut on an Android phone, opens the same places and is refused for any other page.
