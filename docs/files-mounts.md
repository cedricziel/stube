---
description: Show folders from the server's disks in Files, without copying them.
slug: mounted-folders
---

# Show a folder from the server's disk in Files

A mounted folder is a folder that already exists on the server, such as a media disk. Files shows it beside your own files and never changes anything on the disk. Household owners and admins manage mounted folders on the web and in Stube Hub.

You can open, download and copy the files in a mounted folder, in Files and from a network drive. A copy is a file of its own: it uses space in Stube and stays when the disk is gone. A shared link shows mounted files but cannot open them. Photos and Music find the photos and songs in it, unless you [turn that off](#choose-whether-photos-and-music-read-a-folder).

To download a whole mounted folder, open it with no file selected and choose **Details → Download ZIP**, on the web or in Stube Hub. The button is missing while the disk is not connected.

When you copy a folder or download it as a ZIP, `_stube-skipped.txt` in it lists the files that Files could not include. If Stube has no space left even for this list, the copy has none.

![The Mounts page: Media is attached with 1,204 items, the disk of Old scans is not connected, and Music archive can be attached](images/files/mounts.png)

All sample content in this guide is synthetic.

## Attach a folder

1. Open **Files**, then **Mounts**. In a narrow window, **Mounts** is under **More**.
2. Next to the folder, select **Attach…**.
3. Keep the name or type another one.
4. Choose where the folder appears. The place decides who sees the files, and the window says who that is.
5. Select **Attach**.

![Attaching Music archive to the Family space on a phone](images/files/mount-attach-phone.png)

Files looks through the folder and lists what it finds. A large disk takes a while, and the page counts the items meanwhile.

If no folder is offered, ask the person who runs the server. A folder must be named in the server's settings and offered to your household first.

## When a folder has a problem

The page says what is wrong and what you can do. Nothing you see in Files is deleted while a disk is away.

| Mounts says | What to do |
| ----------- | ---------- |
| The folder is not there | Connect its disk, then select **Check again**. |
| The folder is empty now, but it held items | Its disk is probably not connected. Connect it, then select **Check again**. Select **Use the empty folder…** only if the folder is meant to be empty. |
| The server cannot read the folder | Check the disk and the permissions of the folder on the server. |
| The disk came back as a different disk | Select **Use the new disk** if you replaced it. Files then removes what is not on the new disk from its list. |
| A scan found items missing from the disk | Select **Remove** if you deleted them on purpose. Otherwise put them back. |
| The server admin no longer offers this folder | Ask the server admin, or detach the folder. |
| The server admin has to choose another folder | Ask the server admin. The folder overlaps the one where Stube keeps its own data, so Files does not open it. **Admin**, **Storage** says which folder it is. |

**Left out** counts what Files does not show, such as links to other places on the server. A folder that the server's system mounts from another place into this one is left out too, also when it is on the same disk, unless the server admin turned `one_filesystem` off. With `one_filesystem` on, items that Files listed from such a folder before leave the list at the next full scan. Files asks first when that is more than 100 items and more than a quarter of the folder. The files on the disk stay.

## Look for new files now

Files notices most changes by itself. To look at once, select **Scan again**.

## When a file is deleted on the disk

A file that is no longer on the disk disappears from Files and the apps at the next scan. It does not go to the trash, and you cannot restore it in Stube.

If the file is back in the same place within 30 days, everything you did with it is back too, such as favourites and its places in albums. In another place, or later, it counts as a new file.

During these 30 days Stube keeps the previews and tags of the deleted file on the server, although nobody can see them. To remove them at once, [detach the folder](#detach-a-folder).

## Choose whether Photos and Music read a folder

Photos and Music read a mounted folder in the background, one file at a time. Photos finds out when and where a photo or video was taken and makes small previews of it, and Music finds the titles, artists and albums of songs. They never change your files.

To stop this, turn off **Read for Photos and Music** next to the folder. Photos and songs that were already read stay, and you can still open them.

- **How far it is.** While photos or videos wait, people who manage the household see a line in Photos, such as "Photos has read 120 of 1,204 photos and videos from mounted folders." Music shows the same for songs. A large folder can take days. Photos that you upload are read first, and videos come after the photos.
- **Room on the server.** The previews of photos are kept on the server's own disk. When it is almost full, Photos stops making them and goes on when there is more room. Uploads keep their room.
- **Videos.** To make the preview of a video, Photos copies the video to the server for a moment. While there is no room for the copy, the video waits. A video over 2 GB gets no preview.
- **Not yet.** Photos does not look for faces in mounted photos.
- **Photos you also uploaded.** Photos shows the uploaded one.

![Photos says that it has read 120 of 1,204 photos and videos from mounted folders](images/files/mount-photos-progress.png)

## Detach a folder

Select **Detach…** and confirm. The folder disappears from Files for everyone, and shares and links to its files stop working. The files on the disk stay as they are. Favourites and places in albums are lost for these files, also if you attach the folder again.

![The question before Media is detached, on a phone](images/files/mount-detach-phone.png)

## Offer a folder to a household

Only the server admin can do this. The folder must be named in the server's settings file, or [added in Admin](#add-a-folder-in-admin).

1. Open **Admin**, then **Storage**.
2. Under **Folders on the server's disks**, select **Show folders** and confirm that it is you.
3. Next to the folder, select **Choose households**.
4. Tick the households, or **Every household**, and select **Save**.

![Choosing the households that may use a folder](images/admin/mount-households.png)

The owners and admins of those households now find the folder under **Mounts**. A household you take away can no longer use the folder after a few minutes. The files on the disk stay.

## Add a folder in Admin

Only the server admin can do this. Name the disk in the server's settings file once, then restart Stube:

```toml
[modules.files.mount_roots.disk]
path = "/srv/disk"
```

`disk` is a short name of your choice. If Stube runs in a container, give the container this folder first, read-only.

1. Open **Admin**, then **Storage**.
2. Under **Folders on the server's disks**, select **Show folders** and confirm that it is you.
3. Select **Add a folder…** and open the folder you want to show.
4. Keep the name or type another one. Households see this name, not the place on the disk.
5. Select the button with the folder's name, such as **Add Films**. Then choose the households that may use the folder.

![Adding the folder Films from the disk](images/admin/mount-add.png)

You can add folders inside the disk, but not the whole disk. The list leaves out hidden folders, links, other disks and folders that hold Stube's own data.

To rename or remove a folder, open the menu next to it. When you remove a folder, households can no longer use it. The files on the disk stay. If you add the same folder again, it counts as a new one: households attach it again, and earlier shares and links do not come back.

After the server is restored from a backup, nobody can use an added folder until you select **Use this folder**. Check first that it is still the right folder, because the server may now run on another computer.

<!-- contributors -->
## Update the pictures

From the repository root, after `make web`:

```sh
GUIDE_SHOTS="$PWD/docs/images" pnpm exec vitest run --project module-host-page-e2e guide-pictures -t files-mounts
VITE_GUIDE_SHOTS="$PWD/docs/images/admin" pnpm exec vitest run --project system-browser guide-pictures -t files-mounts
```
<!-- /contributors -->
