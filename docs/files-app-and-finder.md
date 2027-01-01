---
description: Open, attach and save your Stube files in the Files app and Finder.
slug: files-app-and-finder
---

# Use Stube in the Files app and Finder

Stube can be a place in the Files app on your iPhone or iPad, and in Finder on your Mac. You can then open and save your files from other apps, or attach one to a mail, without opening Stube Hub.

You need Stube Hub on iOS or iPadOS 17.4, macOS 14, or later.

## Turn it on

1. Open Hub and choose **Settings**.
2. Choose **Show in Files** on an iPhone or iPad, or **Show in Finder** on a Mac.
3. Choose **Turn on**. You don't type a password.

<img src="images/general-modules/show-in-files.png" alt="The Show in Files page in Hub on an iPhone: two short explanations and the button Turn on." width="393">

If something is in the way:

| What you see | What to do |
| --- | --- |
| **Show in Files** or **Show in Finder** is missing | Update Hub. Files must also be turned on for your household. |
| "Your server needs an update before it can do this." | Ask the person who runs your server to update Stube. |
| **Turned off by your Mac** | Open System Settings, search for "Extensions" and turn on Stube Hub there. |

## Find your files

Stube has the name of your household. In the Files app, look under **Browse**, then **Locations**. In Finder, look under **Locations** in the sidebar.

Inside are **Home**, with your own files, and a folder for each shared space you can view. Two things are missing there, so open them in Files in Hub or on the web:

- files in [mounted folders](files-mounts.md)
- folders that somebody shared with you on their own, outside a shared space

Changes that other people make appear when your device next checks. While Hub is running, that is about once a minute. Otherwise your device decides when to check, for example when you open the folder.

## Attach a file to a mail or message

Choose to attach a file, as you would for any other file on your device. In the window that opens, go to your household under **Locations** and choose the file. Your device downloads it first if it has to.

## Save and organize

Open a file, change it and save it as usual. Your device sends the change to Stube.

A save replaces what was in the file for everyone who can open it. Notes (Markdown files) keep every earlier version. Any other file keeps one previous save, and only in your Home. To go back, open the file's **Details** in Files, in Hub or on the web. Before a big change to another file in a shared space, make a copy.

**If somebody else changed the file too**, nothing is lost. The file holds their version. Yours is beside it, with your device in its name, such as `Budget (edited on iPhone).xlsx`. Compare the two and keep what you need.

Where you can edit, you can also add folders, and rename or move files. In a space you can only view, you can open and copy files but not change them.

A file you delete goes to the trash in Stube. You can restore it from **Trash** in Files, in Hub or on the web. If you delete it from the trash too, it is gone for good, also when you do that in Finder or the Files app.

## Use a file without a connection

On a Mac, select one or more files or folders in Finder, right-click them and choose **Keep Downloaded**. Your Mac downloads them and keeps them, along with anything that is added to a kept folder later. Wait until the download has finished before you go offline. Changes you make offline are sent when you are connected again.

To end it, right-click the same files or folders and choose **Stop Keeping Downloaded**. The copies stay until your Mac needs the space. The choice counts for this Mac only.

## See versions and sharing

On a Mac, right-click a file or folder in Finder and choose **Open in Hub**. Hub opens it in Files, where its **Details** show who can open it and, for notes, earlier versions. This entry is not there on an iPhone or iPad. Open the file in Hub instead.

## Turn it off

Open the same page in Hub and choose **Turn off**. Signing out of Hub or switching the household turns it off too.

If you no longer have the device, open **Settings → Sessions and devices** in Hub on another device, or on the web. Find **Stube in Files and Finder** and sign it out. Hub stays signed in on the lost device, so sign that out as well.

When the place goes, the copies your device downloaded go with it. Your files stay in Stube. A device without a connection removes its copies only after it is online again.

### If a change was not sent yet

**On a Mac**, Hub shows **Check your changes** in Settings. Your Mac kept the changes in a folder, and Hub names it. Choose **Show folder**, copy what you need back into Stube, then choose **Done**.

**On an iPhone or iPad**, the place stays so that your change is not lost, but it is signed out. Open **Show in Files** in Hub with the same account and household, and choose **Sign in again**. Your device can then send the change.

<!-- contributors -->
## Update the picture

The picture is a render of the real widget with synthetic data. To draw it again, run this from `clients/apps/general/`:

```sh
GENERAL_SCREEN_EXPORT_DIR=../../../docs/images/general-modules flutter test test/screen_export_test.dart --dart-define=GENERAL_SCREEN=show-in-files
```

There is no picture of the Files app or Finder yet, because those need a real device.
<!-- /contributors -->
