# Open a Files link in Hub from another app

Another app or a shortcut can send a Files folder or file to Hub. This is for links that something else builds, such as a Shortcuts automation on an iPhone or a shortcut on an Android phone. If you have the link yourself, paste it in **Settings → Open a link** (see [Your apps in Hub](general-modules.md#open-a-files-link)).

An iPhone and an Android phone read the link in the same way and apply the same checks. They differ in one thing: an iPhone opens the folder or file once the checks pass, and an Android phone first shows the address and waits until you choose **Open**.

## The link

```text
dev.stube.general:/open?url=<web address, percent-encoded>
```

The web address is the one Files shows in the browser for the folder or file, `https://<your server>/app/files/folder/<id>` or `…/file/<id>`. Percent-encode all of it, including the `:` and `/`, so that it sits inside the link as one value.

Example for a folder on `home.example.org`. Change the server and the id:

```text
dev.stube.general:/open?url=https%3A%2F%2Fhome.example.org%2Fapp%2Ffiles%2Ffolder%2Fstube%3Afiles%3Afolder%3A0190aa00-0000-7000-8000-000000000001
```

Use exactly this form. Hub refuses `dev.stube.general://open?…`, a second `url`, any other parameter, a `#` part and a web address longer than 2048 characters. It accepts only letters, digits, `-`, `.`, `_`, `~` and `%XX` after `url=`, so an address that is not encoded, or that uses `+` for a space, is refused. Write the scheme in lower case: only an iPhone also accepts capitals, because it hands Hub the link as you wrote it.

## Open it from Shortcuts (iPhone)

1. In Shortcuts, create a shortcut and add the **Open URLs** action.
2. Put the link above in the action, with your server and the id from Files.
3. Run the shortcut. Hub opens, and the **Files** tab shows the folder or file. iOS may ask you to confirm that it opens Hub.

## Open it from a shortcut (Android)

Start the link with a home-screen shortcut or another tool that opens a link. Hub shows the web address on the **Open a link** screen, makes no request and opens nothing until you choose **Open**. Sharing the plain web address from another app works the same way (see [Your apps in Hub](general-modules.md#open-a-link-shared-from-another-app-android)).

## What Hub checks

Hub treats the link as a pasted link. On an iPhone it opens the link as soon as all of this holds; on an Android phone it does so when you choose **Open**:

- You are signed in to Hub on the server named in the web address. A link to another server is not opened and nothing is sent to it.
- Your account may read Files in the household you are in, and the server offers that page to Hub.
- That household can see the folder or file. If not, Hub says it isn't available in the household, and Files stays where it was.

Hub never fetches or follows the web address, and the link never signs you in. Sign-in has its own, separate callback.

If Hub is closed, it starts and loads your household's apps first. A link that arrives while you are signed out is dropped at once, so signing in afterwards opens nothing; open it again. Signing out or switching households drops a link that Hub has not opened or shown yet. On an iPhone, opening a link twice in a row opens it once, a newer link replaces an older one that is still being checked, and a link that Hub could not use within a minute is dropped. On an Android phone, a newer link replaces the screen of an older one, and closing the screen opens nothing.

## Limits

- Any app on the phone can register or send the same `dev.stube.general` scheme, and neither iOS nor Android tells Hub who sent a link. That's why a link can only move Hub to a Files object you could already open, and nothing in it is trusted. Android adds a review step for the same reason.
- There is no link that works for every server. A universal link needs a domain that Hub's build is tied to, and a self-hosted server isn't.
- Only Files folders and files open. Links to other apps are not handled yet.
