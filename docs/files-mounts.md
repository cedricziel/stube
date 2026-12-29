---
description: Show folders from the server's disks in Files, without copying them.
slug: mounted-folders
---

# Show a folder from the server's disk in Files

A mounted folder is a folder that already exists on the server, such as a media disk. Files shows it beside your own files and never changes anything on the disk. Household owners and admins manage mounted folders on the web and in Stube Hub.

Files lists and finds what is in a mounted folder. It cannot open or download those files yet.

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

## Detach a folder

Select **Detach…** and confirm. The folder disappears from Files for everyone, and shares and links to its files stop working. The files on the disk stay as they are, and you can attach the folder again.

## Offer a folder to a household

Only the server admin can do this. The folder must be named in the server's settings file first.

1. Open **Admin**, then **Storage**.
2. Under **Folders on the server's disks**, select **Show folders** and confirm that it is you.
3. Next to the folder, select **Choose households**.
4. Tick the households, or **Every household**, and select **Save**.

![Choosing the households that may use a folder](images/admin/mount-households.png)

The owners and admins of those households now find the folder under **Mounts**. A household you take away can no longer use the folder after a few minutes. The files on the disk stay.

<!-- contributors -->
## Update the pictures

From the repository root, after `make web`:

```sh
GUIDE_SHOTS="$PWD/docs/images" pnpm exec vitest run --project module-host-page-e2e guide-pictures -t files-mounts
VITE_GUIDE_SHOTS="$PWD/docs/images/admin" pnpm exec vitest run --project system-browser guide-pictures -t files-mounts
```
<!-- /contributors -->
