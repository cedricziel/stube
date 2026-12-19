# Open a Files link in Hub from another app (iPhone)

On an iPhone, another app or a shortcut can open a Files folder or file in Hub. This is for links that something else builds, such as a Shortcuts automation. If you have the link yourself, paste it in **Settings → Open a link** (see [Your apps in Hub](general-modules.md#open-a-files-link)).

## The link

```text
dev.stube.general:/open?url=<web address, percent-encoded>
```

The web address is the one Files shows in the browser for the folder or file, `https://<your server>/app/files/folder/<id>` or `…/file/<id>`. Percent-encode all of it, including the `:` and `/`, so that it sits inside the link as one value.

Example for a folder on `home.example.org`. Change the server and the id:

```text
dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A0190aa00-0000-7000-8000-000000000001
```

Use exactly this form. Hub refuses `dev.stube.general://open?…`, a second `url`, any other parameter and a `#` part.

## Open it from Shortcuts

1. In Shortcuts, create a shortcut and add the **Open URLs** action.
2. Put the link above in the action, with your server and the id from Files.
3. Run the shortcut. Hub opens, and the **Files** tab shows the folder or file. iOS may ask you to confirm that it opens Hub.

## What Hub checks

Hub treats the link as a pasted link and opens it only when all of this holds:

- You are signed in to Hub on the server named in the web address. A link to another server is not opened and nothing is sent to it.
- Your account may read Files in the household you are in, and the server offers that page to Hub.
- That household can see the folder or file. If not, Hub says it isn't available in the household, and Files stays where it was.

Hub never fetches or follows the web address, and the link never signs you in. Sign-in has its own, separate callback.

If Hub is closed, it starts, loads your household's apps, and then opens the link. A link that Hub could not use within a minute, for example because you were signed out, is dropped. Open it again. Opening a link twice in a row opens it once, and a newer link replaces an older one that is still being checked.

## Limits

- Any app on the phone can register the same `dev.stube.general` scheme, and iOS doesn't tell Hub who sent a link. That's why a link can only move Hub to a Files object you could already open, and nothing in it is trusted.
- There is no link that works for every server. A universal link needs a domain that Hub's build is tied to, and a self-hosted server isn't.
- Only Files folders and files open. Links to other apps are not handled yet.
