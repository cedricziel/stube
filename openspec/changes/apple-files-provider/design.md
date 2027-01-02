# Design

## Context

See proposal.md for the reason. What exists shapes the approach:

- Files already has stable IDs, a content version and a row version per node, a change state per space, conditional writes, byte ranges, previews, a trash and resumable uploads.
- A refresh token works once. Using it from two processes counts as theft and ends the sign-in, so an extension cannot share Hub's.
- `hub-watch-direct-connection` lets Hub hand the Watch a sign-in of its own with a code that is already approved.
- Saving a file asked for `core:write`, which also opens the household, shares, tokens and sign-ins.
- Apple runs the extension in its own process, starts and stops it at will, and keeps the local copies itself.

A small test extension on Xcode 27.3 showed what the two systems offer:

| | iPhone and iPad (from 17.4) | Mac |
| --- | --- | --- |
| Listing, opening, saving, previews | yes | yes |
| Trash | yes, can be switched off only from iOS 18 | from macOS 13 |
| **Keep Downloaded** set by the extension | no | from macOS 13 |
| Reading parts of a file | no, always the whole file | from macOS 12.3 |
| Search answered by the extension | no | from macOS 26 |
| Keeping unsent drafts when the place is removed | no | yes |
| Works without the member allowing it | yes | no, System Settings asks first |

## Goals / Non-Goals

**Goals:** no lost edit, no file that stays after access ended and the device was online, one implementation for both platforms, and a sign-in that cannot do more than files.

**Non-Goals:** a second sync engine, a shared database with Hub, push through Apple, and code shared with the Dart sync of **Offline folder**.

## Decisions

### Apple keeps the copies, Stube answers questions

The extension implements the replicated File Provider protocol: the system owns downloads, eviction, local edits and retries, and asks the extension to list, fetch, create, change and delete. The extension keeps no index of files. The older protocol, where the app manages the copies itself, exists only on iOS. A sync engine of our own, as **Offline folder** has, would repeat what the system does and could not show files that are not downloaded.

### One Swift package, two thin extensions

`clients/swift/StubeFiles` holds the translation between Files and the File Provider types, the change states, the saves and the sign-in. It depends on `StubeAPI` only. The iOS and macOS extension targets hold the principal class and their entitlements. Tests call the package against a fake HTTP server, without a device.

Hub runs on macOS 12 and later, and the package compiles for it, but the place exists only from macOS 14. On older versions Hub registers no channel for it, so it is not offered.

The Mac extension shares the principal class, the `Info.plist` and the German strings with iOS by reference. Its own entitlements add the app sandbox, which macOS requires of an extension, and the network client. It is in the same app group as on iOS, because the shared `Info.plist` names it.

Apple's upload check refuses an iOS extension whose `Info.plist` lacks `NSExtensionFileProviderDocumentGroup` (error 90360), although Apple's documentation names no such duty for a replicated extension. The key takes an app group, `group.dev.stube.general.files`, which only the extension is in and which nothing uses otherwise. The signing lane checks that the signed extension has the group its `Info.plist` names. `STUBE_FILES_EXTENSION` in `ios/FilesExtension/Switch.xcconfig` can still take the extension out of Hub on iOS, which also hides **Show in Files**, should Apple refuse it again.

macOS kills a program that names a Keychain group without a provisioning profile. So on the Mac the build setting `STUBE_FILES_EXTENSION` is off by default: every build compiles the extension, and only a signed build that turns the setting on contains it. The Mac signing lane turns it on, signs Hub and the extension with their own profiles, and checks both before an upload. Hub's Keychain groups are only in `AppStore.entitlements`. Hub's first group has the name of its application identifier, the group its tokens are already in, so an installed Hub stays signed in; the first signed build checks that.

### Item identity

An item's identifier is its global ID, so a rename or move keeps it. The root lists the spaces: a space's folder has the identifier of its root folder, and its name is the space's name, or **Home**. Nothing can be created, renamed or trashed at the top level, because a space is made in Hub.

The content version is `content_version` and the metadata version is `version`. A download asks for the content version it was told, so that new bytes are never stored under an old version. External nodes, whose bytes the server does not hand out, are left out of listings.

### Changes

An anchor is a small JSON document: a format number and the change state of every space, by space ID. The extension keeps the last 20 as files and gives the system a short token for each, because the system takes an anchor of more than 500 bytes for expired, which three spaces already reach. A token without a file is expired too. For a change request the extension asks each space for what changed since its state, reads those nodes in batches of 100, and reports nodes it can no longer view as deleted. It asks about nodes that a space reports as gone as well, because a file that moved to another space is gone from its old one. It asks every space each time, because the server seals a state anew for every answer, so two states cannot be compared. A space without changes keeps the state the anchor had. A space that disappeared is reported as deleted, a new one as an added folder. When a space answers 410 `cannot-calculate-changes`, the anchor counts as expired and the system lists again. That is also what happens after every change of visibility, because the ACL epoch is part of the state.

An anchor holds IDs and states, never names.

The files lie in folders named after the place. Its identifier names an account and a household, which was 327 characters on a real Mac, and a name holds at most 255 bytes. A long identifier is therefore split into folders inside each other. The system lists again at once when an anchor expired, so the extension only says so when it can hand out a new one. While the server cannot be reached or nothing can be stored, it reports that error instead and the system waits before it asks again.

The system asks for changes when somebody looks at a folder. Hub signals it too, always for the working set, because the system ignores other signals: when it opens or comes back to the front, and once a minute while it runs, also behind other windows on the Mac. The server has no event stream yet; once it has one, Hub can signal from it instead of by the clock. There is no push through Apple, because that would tell Apple when a household changes files.

### Open in Hub

On the Mac the extension adds **Open in Hub** to the context menu as an action of its own (`NSFileProviderCustomAction`). It hands Hub the documented link `dev.stube.general:/open?url=<web address>`, so Hub checks it like any other link and says when the file is not available. The extension opens the Hub that contains it by its path, so no other app that claims the same scheme gets the link.

iPhone and iPad do not get the entry. There an action would need a second extension with a screen of its own, and Apple documents opening the containing app only for Today widgets and iMessage apps.

### Keep Downloaded

On the Mac the extension adds **Keep Downloaded** and **Stop Keeping Downloaded** to the context menu. It stores the IDs of the chosen items in a file of its own on the device, and gives each the policy `downloadEagerlyAndKeepDownloaded`. Everything else has `inherited`, so the system passes the choice of a folder on to all it holds, also to what is added later. After **Stop Keeping Downloaded** the copies stay until the Mac needs the room.

The anchor holds which items the system knows to keep. A change request reports those that differ, so the system hears of every choice once, also after a restart. The choice belongs to one device and is not sent to the server. An item that is gone is forgotten.

### Saving

A save uploads the bytes in resumable parts and then attaches them with `createFile` or `replaceFileContent`. The `Idempotency-Key` is derived from the item, its base version and the BLAKE3 hash of the new bytes, so a repeat after a lost reply or a restarted extension changes nothing twice.

- **New item:** `on_conflict: rename`, so a taken name gets a number, and the system takes that name over. When the bytes are the same, the existing file is adopted. A collision is never reported: in the simulator the system then renamed the file that had the name, which may be somebody else's.
- **File gone:** the draft is added again under its old name, then the system is told that the item does not exist. The system sent the same draft again as a new file, which is adopted by its bytes. Without that repeat the draft is still on the server.
- **Changed content:** `If-Match` with the base version. After 412 the local draft is saved beside the original as "Name (edited on Anna's Mac).ext", with the device's name as Hub knows it, and the answer for the original carries the server's version and asks the system to fetch it. Nothing is merged and nothing dropped.
- **Rename and move:** `If-Match` with the row version. After 412 the server's name and place win, because no content is at stake.
- **Trash:** always the trash of the space, never a permanent deletion. The place shows the trash of all spaces as one. Only an item that the device already knew to be in the trash is deleted for good: the system repeats a deletion whose answer was lost, and by then the first one may have moved the item there. The metadata version says so. Moving an item out of the trash restores it, and a taken name gets a number. The Files app offers Recover only for what was trashed in the Files app itself; what was trashed elsewhere is listed there and restored in Hub or on the web. If the answer to a deletion is lost and the change feed reports the item first, the item is in Stube's trash but missing from Recently Deleted.
- **Refused by the server:** a refused draft is never thrown away. It stays on the device, marked as not sent. Answering with the server's version would undo the edit without a trace, so that is only done when no content is at stake.

A space with `can_edit: false` offers no writing, so apps show its files as read-only from the start. That only guides the apps: the system still passes on direct changes, and the server refuses them. The server keeps a refusal under its key as well, so a refused change is asked once more under a new key. That way a draft arrives after the member got access back. In the simulator, items that allowed nothing but reading did not appear at all. Group 5 checks this on a real device before choosing what a read-only item allows.

Files that only matter to the local machine (`.DS_Store`, lock and temporary files) are excluded from sync, by a fixed list.

### A sign-in of its own

The code and its redemption follow the Watch: a row in `core.device_authorizations`, approved, 60 seconds, linked to Hub's refresh family, redeemed by a preregistered public client that cannot start a request itself. The client is `stube-files-provider`. The Watch's code path becomes one function with a client and a scope list, not a copy.

Hub's native side redeems the code and stores the refresh token in a Keychain group shared with the extension, on this device only and readable after the first unlock, because the system also syncs while the screen is locked. From then on only the extension renews it, one renewal at a time, and stores the new token before using it. Hub deletes it when the member turns the place off.

Turning the place on again ends the previous one, so a member sees one entry per device.

### `core:upload`

The scope opens uploading and attaching a blob. `core:write` includes it, so no existing client changes. The alternatives were giving the extension `core:write`, which would let a stolen sign-in invite people and create tokens, or saving through WebDAV, which needs no core scope but cannot resume.

### When access ends

Opening a file changes when it was last used, and the system hands that over as a change. It is answered on the device, from the version, because a change that waits counts as a draft.

The system needs about three seconds to notice an edit, so a place goes only after nothing waited there for eight. In the iOS 27.2 simulator it took 1.4 to 2.3 seconds, also while the Mac was building.

After `invalid_grant` or a 401 that a renewal does not fix, the extension reports that it is not signed in and stops asking. What follows depends on unsent drafts:

- **Nothing waits to be sent:** the place and its downloaded copies are removed.
- **Mac, with drafts:** the place is removed with the option that keeps unsent drafts in a folder outside it, and Hub names that folder. Hub does this, also for a sign-in that ended while it was closed: the extension could tell nobody where the drafts went. Hub points to the folder until the member has seen it. The place waits for late edits here too, because Apple does not say whether an edit it has not noticed is kept. Nor does Apple say where the folder is or that it holds only unsent changes; the first signed build checks both.
- **iPhone and iPad, with drafts:** the system would delete them with the place. So the downloaded copies without changes are removed, the place stays signed out with the drafts in it, and Hub asks whether to sign in again or to discard them.

Hub does this, and the extension does it when Hub is closed and the system allows it. The extension cannot tell a lost reply from an ended sign-in, so it never reconnects by itself.

A device that stays offline keeps its downloaded copies. The guide says so.

### Portability

Nothing new lands on the server's disk. Files saved through the extension are ordinary managed files.

### Data, events and contracts

The column that links a code to Hub's family comes with the Watch's migration, so this change adds none. No new event, no new module schema, no change to `Module` or `ModuleCtx`. `stube-sdk` gains the constant `UPLOAD_SCOPE`, additive.

## Risks / Trade-offs

- [A member can turn the place off in the Mac's System Settings, and then it is missing from Finder] → Hub detects that and shows the way there. Apple documents the place as allowed from the start on the Mac; the first signed build checks that.
- [A renewal's reply gets lost and ends the sign-in] → A retry within 60 seconds. After that one tap in Hub. Drafts that were not sent survive.
- [A household of 100 000 files makes the first listing slow] → Folders are listed when opened. The working set reports changes only.
- [An app saves very often] → Each save is a version, as everywhere in Files.
- [Case or Unicode differences between names] → The server's rule decides, and a taken name gets a number.
- [Items could behave differently on iOS 17 and 18, which no simulator here can run] → The guide names the versions that were checked.
- [New Apple identifiers and profiles are needed before a TestFlight build] → Simulator builds work without them, signed ad hoc so that the Keychain group exists. The Mac extension needs real signing. Creating them is the owner's step.

## Migration Plan

The server ships first. Hub offers the place only when the server knows the sign-in. To roll back, remove the setting from Hub, which removes the place on its next start, and end the `stube-files-provider` sign-ins.
