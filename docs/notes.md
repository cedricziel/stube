---
description: Write notes, keep them in notebooks and share a notebook.
slug: notes
---

# Write and keep notes

Open **Notes** on the web or in [Stube Hub](general-modules.md). The first time, you get a notebook called **Notes** that only you can see. Each note is a Markdown file in Files, so your notes keep their versions, turn up in search and stay readable without Stube.

![A notebook with folders on the left and the note Packing list on the right](images/notes/notebook.png)

On a phone, the list and the note take turns. The arrow at the top brings you back to the list.

<img src="images/notes/hub.png" alt="The note Garden in Hub on a phone, with an arrow back to the list" width="300">

## Write a note

1. Select **+** (**New note**) and start typing. The first line becomes the name, so `# Shopping` makes a note called Shopping.
2. Press Enter and go on writing. Notes saves by itself.

An empty note leaves nothing behind. If the name is taken, the new note gets a number, such as Shopping (1).

To change a note, open it, click or tap where you want to write, and type. The note looks finished while you write. The Markdown signs show only around the words your cursor is in.

Notes saves by itself: shortly after you stop typing, at least every 30 seconds while you go on, and when you leave the note. The words at the top of the note say **Saving…** or **Saved**. To save at once, press Ctrl+S, or Cmd+S on a Mac.

If the connection is lost, the top says **Not saved: no connection**. Go on writing. Notes saves your text once the connection is back. If the page reloads or the browser tab closes before that, your text stays on the device. See [Text that is not saved yet](#text-that-is-not-saved-yet). If somebody else changed other lines at the same time, the note gets the changes of both of you. If you both changed the same place, both texts are kept, and yours is in a note of its own beside it.

A new note gets its name from its first line, when you go to the next line or leave the note.

To tick something off, select its box. Nothing else in the note changes. If the box goes back, Notes tells you why.

Type `/` to insert a heading, a list, a checkbox, a table, a quote, code, a picture, a link or the date of today. Keep typing to narrow the choices, such as `/ta` for a table. To make words bold or italic or to link them, select them and use the bar beside them. On a phone, the bar is at the bottom while you write.

In a table, press Tab for the next cell and Enter for the row below. At the end of the table, both add a row.

If the note begins with a heading, that is its title. The file keeps its own name, which you see at the top and in the list. To use the title for the file too, select **More** and **Name the file**. A note without a heading shows its file name as the title. Select that title to rename the note.

You can write with Markdown: `#` for a heading, `-` for a list, `- [ ]` for a checkbox and `**bold**` for bold text. To see all signs of a note, select **More** and **Show Markdown**.

To follow a link, click it and select **Open** beside it, or hold Ctrl, or Cmd on a Mac, while you click. If you may only read the notebook, a click is enough.

## Text that is not saved yet

What you type in a note stays in your browser, encrypted, until the server has it. If the page reloads or closes too early, open Notes again in the same browser on the same device, with the same account and household. Notes saves the text by itself once there is a connection, even if you don't open the note. Then the text is deleted from the device.

This works for new notes too. So far it is checked in Chromium, which Chrome and Edge are built on, and in Firefox for notes that were saved before. In any other browser, in Hub, and for a new note in Firefox, leave Notes open until your text is saved.

If a note says "This browser does not keep unsaved text", leave its page open until the note is saved. This happens when the browser refuses to store anything, for example because the address of your server does not start with `https://`.

### When you can't open the note any more

If the note was deleted, or you lost access to it, your own text is still there. Notes says so above the list. Select **Show my text**, then:

- **Save as a new note** saves it in a notebook you choose and deletes it from the device.
- **Copy text** copies it. The text also stays on the device.
- **Delete from this device** deletes it after a question. Stube has no other copy.

### When a new note may be there twice

If the connection broke while Stube made a new note, Notes asks again and you still get one note. After 23 hours it can't be sure of that any more, so it sends nothing. It says above the list that Stube never confirmed the note. Look whether the note is there. Then select **Show my text**, and save the text as a new note or delete it from the device.

### Who can read it, and how to remove it

This text is not a backup. It is only on this one device, and a browser can clear its data. Somebody who can use your unlocked device can read it. Another person who signs in to Stube in the same browser does not see it.

There is no time limit. The text stays until it is saved or you delete it, also when your sign-in expires. To remove it, sign out. If unsaved text is on the device, Stube asks first: **Save first** opens Notes to save it, and **Sign out and delete** deletes it. If you are signed out already, sign in and out again, or clear the browser's data for the address of your server.

If you run the server, give Stube an address of its own, such as `stube.example.com`. Another program under the same name and port, for example at `example.com/other`, shares the browser's storage with Stube.

## Find a note

Press Ctrl+O, or Cmd+O on a Mac, or select the magnifying glass. Type a part of the name or of its folder and press Enter. The arrow keys choose another note.

![Typing "pack" offers Packing list and Backpack repair by name, then Garden and Lake house by their text](images/notes/open-note.png)

The notes with your words in their text follow below, under **In the text**. This looks in the open notebook only. If Notes says that there may be more, add a word. A note you have just written can take a moment to appear there.

To look through all notebooks and everything else at once, use the household search.

## Link one note to another

Type `[[` while you edit. Notes offers the names of this notebook. Choose one with the arrow keys and Enter, and the link is complete.

![Typing "[[br" offers the note Bread in Recipes](images/notes/suggest.png)

| You write | You get |
| --- | --- |
| `[[Bread]]` | A link to the note Bread |
| `[[Bread#Oven]]` | A link to the heading Oven in that note |
| `[[Bread\|the recipe]]` | The same link, shown as "the recipe" |

Select a link to open its note. If there is no such note yet, the link looks different, and selecting it starts one with that name. In a notebook you can only view, Notes tells you that there is no such note here. It says the same about a note that you are not allowed to open.

If several notes share a name, a link leads to the one in the same folder first. Write the folder too, such as `[[Recipes/Bread]]`, to name another one. The suggestions do that for you.

The links work in Files too, when you open the note there.

Ordinary links, as other apps write them, work as well. They name a file by its place, seen from the folder of the note:

| You write | You get |
| --- | --- |
| `[the recipe](Bread.md)` | A link to the note Bread in the same folder |
| `[the recipe](../Recipes/Bread.md#Oven)` | A link to the heading Oven in that note |
| `[the oven](#Oven)` | A link to a heading in the same note |
| `[the tickets](Trips/Tickets.pdf)` | A link to another file of the notebook, which opens in Files |

The ending is part of the name here, so `[the recipe](Bread)` opens nothing. A link that leads out of the notebook does not open, and Notes says so.

**Linked from**, below a note, lists the notes that link to it. It names only notes you can open. A link you just wrote shows there within a few seconds.

![The note Bread with a tag. Below it, Linked from names Packing list in Trips](images/notes/linked.png)

## Go back to an earlier text

Every save stays a version, for as long as the note exists. Versions use storage of the person who saved.

1. Open the note in **Files** and select **Details**.
2. Under **Versions**, find the time you want. The saves of one person with less than 30 minutes between them are one line, such as "Today, 10:40 – 11:05, Anna · 60 saves".
3. Select **Show** to read the last text of that time. To choose a single save, or the text from before, select the line to open it.
4. Select **Restore** to bring that text back.

The text you replace becomes a version too, so you can go back again.

## Rename a note

Open the note and select **More** and **Rename**. While you type, Notes says how many notes link here and will get the new name. If the notebook is shared, that includes notes other people wrote.

![Renaming Bread: one note links here and will get the new name](images/notes/rename.png)

Some notes can keep the old name: notes you may not change, notes somebody else saves at the same moment, and the rest when they hold more than 16 MB of text together. Notes tells you how many before and after you rename. Each changed note keeps its earlier version.

If you can open only a part of the notebook, only the note gets the new name. Links to it do not change, and Notes tells you so.

Notes can change the links in at most 200 notes at a time. When more link here, it tells you the number and offers **Rename only the note**. Links to the old name then stop working.

Ordinary links such as `[the recipe](Recipes/Bread.md)` get the new name too. After the update that brings this, Notes reads your notes once more in the background. Until it has read a note, a rename leaves the ordinary links in it as they are and does not count them. Links in double square brackets are not affected.

A rename or a move in Files, or by another program, changes no links.

## Move a note to another folder

Open the note and select **More** and **Move**. Choose a folder of the same notebook. Before you move the note, Notes says in how many notes the links will change so that they still work, and names the notes with a link that may stop working. Then select **Move**.

![Moving Bread: links in one note will change, and one note may keep a link that stops working](images/notes/move.png)

Links and pictures in the note itself keep working too. The pictures stay in their folder. Each changed note keeps its earlier version.

To take the move back, select **Undo** at the bottom of Notes. The note goes back to its folder, and the changed notes get their earlier text. If somebody edited one of them in the meantime, their text stays and only its links change.

The limits are the same as for a rename. When links in more than 200 notes would have to change, Notes offers **Move only the note**. To move a note to another notebook, use Files. That changes no links.

## Go back to an earlier version

Notes keeps every save of a note. To see them, open the note and select **More** and **Versions**. Saves that one person made shortly after each other are one line. Select that line to see each of them.

![The versions of the note Garden, each with Show beside it](images/notes/versions.png)

Select **Show** beside a version to read it. To bring it back, select **Restore** there. Everybody who can open the note then sees that text. The text you replace stays in the list, with everything you typed last.

![The text of an earlier version, with Restore below it](images/notes/version-text.png)

Who can see the versions of a note is the same as in Files. In your own Home, only you see them, even if you share the note.

## Delete a note

Open the note and select **More** and **Delete**. The note goes to the trash with everything you typed. To take that back, select **Undo** at the bottom of Notes.

![The note Garden is in the trash, with Undo beside it](images/notes/delete.png)

After you close that line, delete another note or leave Notes, open **Trash** in Files to restore the note. It stays there for 30 days, unless your household changed that. Restoring brings back its earlier versions too. Links in other notes stay as they are, so they work again once the note is back.

## Sort notes with tags

Write `#recipe` anywhere in a note. The tags of the notebook are listed below the folders, each with its number of notes. Select a tag there or in a note to list its notes.

## Show a picture

Paste a picture or a screenshot into a note, or drag picture files onto it. To choose pictures from your device, select **More** and **Add a picture**, or type `/picture`. On a phone, the picture button is in the bar at the bottom while you write. You can add several at once.

![Two pictures on their way into the note Garden, each with Remove beside it](images/notes/picture.png)

Each picture shows where you added it while it uploads. You can go on writing or leave the note. Notes adds the picture once it is uploaded. Keep the browser tab or Hub open until then. If an upload fails, the note says why at that place. Select **Try again** or **Remove**. Your text stays as it is.

The picture is saved in the folder of the note. A screenshot has no name of its own, so it gets the name of the note and the date, such as Garden 2026-12-29.png. No other file is written over. A note can show JPEG, PNG, GIF, WebP, AVIF and HEIC pictures. **Remove** takes away a picture that is not in the note yet. To delete one that is, remove its line from the note and delete the file in Files.

You need permission to edit the notebook.

To show a picture that is in the notebook already, type `![[` and choose it, or write its name: `![[Map.png]]`. Add a width, such as `![[Map.png|300]]`, to make it smaller. `![The map](Trips/Map.png)` works too. Notes never loads pictures from the internet.

## Write the note for today

Select the calendar (**Today**). Notes opens today's note in the folder **Daily**, or starts it. It is saved once you write something.

## Keep several notebooks

Select the name of the notebook at the top of the list.

![The notebook menu: two notebooks, New notebook, Use a folder as notebook, Share and Remove](images/notes/menu.png)

- **New notebook** makes a private one in your Home.
- **Use a folder as notebook** shows a folder you already have. Nothing in the folder changes. Files other than Markdown, and folders whose name starts with a dot, stay where they are and are not listed.
- **Share this notebook** lets you choose who can view or edit it. A shared notebook appears in their Notes. The line below the name says who can see the notebook.
- **Remove this notebook** takes it out of Notes. The folder and all its notes stay in Files.

Everyone who can edit the folder of a shared notebook can remove the notebook, for all of you. Anyone who can edit it can also bring it back with **Use a folder as notebook**.

## Work with the same notes elsewhere

A notebook is an ordinary folder. You can open its notes in Files, sync it to your computer or connect with WebDAV and use another editor. A change made there shows in Notes within about half a minute, and at once when you come back to the tab.

A folder that is on an external disk cannot be a notebook, because Stube only reads external disks.

<!-- contributors -->

The pictures use synthetic data and the real window. To render them again, run this from the repository root and copy the files `notes-wide.png`, `notes-open-note.png`, `notes-menu.png`, `notes-suggest.png`, `notes-linked.png` and `notes-rename.png` to `docs/images/notes/`:

```sh
VITE_CAPTURE=../../.shots pnpm exec vitest run --project files-browser notes.test
```

The picture `picture.png` is `add-desktop-light-coming.png` of the same command with `note-add-pictures` in place of `notes.test`.

The picture `delete.png` is `delete-desktop-light.png` of that command with `notes-delete` in place of `notes.test`.

The pictures `versions.png` and `version-text.png` are `versions-desktop-light.png` and `versions-desktop-light-ask.png` of that command with `notes-versions` in place of `notes.test`.

The picture `move.png` is `move-desktop-light.png` of that command with `notes-move` in place of `notes.test`.

The picture `hub.png` comes from the page Hub loads. Run `make web` first:

```sh
GUIDE_SHOTS="$PWD/docs/images" pnpm exec vitest run clients/packages/stube_module/web/e2e/notes.test.ts
```

`server/crates/stube-files/web/tests/browser/notes.test.ts` opens the same screens in every run.

<!-- /contributors -->
