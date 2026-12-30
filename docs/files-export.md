---
description: Copy your files out of Stube and check every one.
slug: export
---

# Take a checked copy of your files and phone photos

Use your own account in Files on a desktop browser with folder write access, such as Chrome or Edge over HTTPS. Each household member should do this for their own private files.

1. Finish uploading on each device. In Photos, check for skipped or pending items and confirm the originals appear in Files under **Home → Photos**. Keep the phone originals.
2. Open the trial folder in Files. With no file selected, open **Details → Export folder…**. Check the folder name. If the action is missing, check your browser and connection and make sure you're in a managed folder.
3. Select **Choose destination** and grant access to a private local folder with enough space, outside any synced location. Leave both folders alone until the check finishes.
4. Read the verified count and review every warning before closing. Find the new **Stube-…** folder named in the result. Repeat for **Home → Photos** and any other trial folders you haven't covered. Exporting Home itself includes the device folders under Photos.
5. Disconnect from Stube. Open an edited document, a new file and a phone photo with your usual apps. Compare the edited text and photo with the originals you expect. Keep the old library and both copies of any changed file.

Each run copies the current visible tree, including unchanged files. Files reopens each local file and compares its BLAKE3 checksum with the one listed by Stube. Existing copies stay separate. If two names collide on disk, look for the replacement name in the report. The browser dates each local file when it saves it, not with the **Modified** time shown in Files.

## In Hub on Mac

Open **Settings → Checked folder copy**. Pick a managed folder directly under Home, such as **Photos**, then choose a private destination outside synced folders. Hub makes a new **Stube-…** directory there. It includes readable hidden items and never sends edits back. The files remain readable after access ends.

Keep Hub open and leave the folders alone. Going back stops the copy and may leave partial files. Review the verified count and any **Incomplete** warnings, then open files offline as in step 5. Hub skips occupied or unsafe paths. Use the browser for Home itself or a folder deeper in the tree. **Download ZIP** does not check the saved contents, but its files keep the **Modified** time shown in Files.

## If something is missing

A folder warning can cover an entire subtree. Check access, free space and local filename restrictions. The browser refuses to write some names even where your computer allows them, such as `desktop.ini`, `Thumbs.db` and names with `:` or `?`. The report lists each as **could not copy**. A refused folder name leaves out everything inside it. Rename it in Files and export again. A checksum mismatch means the saved copy is unreliable. If the space changed during export, let edits finish and repeat. If Files couldn't check for changes, compare against the folder listing and repeat while the folder is idle. Stopping or closing can leave partial files. Retry into a fresh copy and keep the originals.

The copy includes everything you can read in the folder, even files and folders hidden by the display settings. Files you're not authorized to list aren't named. External mounts, trash, earlier versions, pending uploads, album membership and sharing permissions aren't included. This action never connects to Nextcloud.
