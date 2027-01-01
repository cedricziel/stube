---
title: Roadmap
slug: roadmap
description: See what households can try today, what still needs testing and what comes next.
---

# A home cloud a family can switch to

Start with households using Nextcloud for files and photos. After a month, would both the person running the server and another household member choose to keep using Stube?

## Prioritize Apple devices

Build around **Stube Hub** on iPhone, iPad and Mac. Keep **Stube Photos** as the optional app for automatic camera backup. Members can browse their photos in Hub. The web interface remains available on every platform.

1. [Make Hub recognizable](https://github.com/cedricziel/stube/issues/1869). Use the Stube house on the Home Screen, at launch and in the Dock. Show distinct icons and readable names for enabled apps, including at large text sizes.
2. Check the same task on a compact iPhone and a wide iPad. After sign-in, keep the member in Hub and preserve the selected household when switching views.
3. [Bring folder sync to Hub on Mac](https://github.com/cedricziel/stube/issues/1824). Choose a folder, edit in Finder while offline, reconnect and keep both drafts after a conflict. Show when sync stops. A Mac user should only need to install Hub.

These are delivery priorities. The Linux pilot is still the reference for safe folder sync. Keep existing Android support, but do not describe camera backup as verified on Android: physical Android checks were skipped on December 27, 2026. The Apple device and Linux trial checks below stay open. Record build, simulator and physical device evidence separately. A passing build alone does not establish that background uploads work on a locked iPhone.

## Finish core tasks on all four surfaces

[Track coverage in #1823](https://github.com/cedricziel/stube/issues/1823). A person should be able to start a task on one client and see the result on another. The priorities below take precedence over the original delivery order. Start with a verified backup and a clean restore. Verify file history before rolling out two-way sync. Phone checks and import previews can proceed independently. On December 29, 2026, opening common files, notes, paperwork and search moved ahead of the trial, because a household uses them every day. P1 work started on December 27, 2026, while the remaining P0 device checks stay open. Require evidence for every other P0 outcome before recruiting households for the [trial](switching-trial.md), and exclude households that depend on Android until it is checked.

| Priority | What a household can do | Work |
| --- | --- | --- |
| P0 | Check the last good backup, understand a failure and recover safely | [Backup and recovery](https://github.com/cedricziel/stube/issues/1826) |
| P0 | Preview a move from Nextcloud, verify the copy and sync a laptop folder | [Import](https://github.com/cedricziel/stube/issues/1825) · [Folder sync](https://github.com/cedricziel/stube/issues/1824) |
| P0 | Manage family events and contacts while keeping personal entries private | [Calendar](https://github.com/cedricziel/stube/issues/1829) · [Contacts](https://github.com/cedricziel/stube/issues/1828) |
| P0 | Undo a save, share and export files, check phone backups and contribute photos | [Files](https://github.com/cedricziel/stube/issues/1834) · [Photos](https://github.com/cedricziel/stube/issues/1833) |
| P0 | Open common files in place, use notes daily, and find paperwork and everything else in one search | [Files](https://github.com/cedricziel/stube/issues/1834) · [Notes](https://github.com/cedricziel/stube/issues/1827) · [Documents](https://github.com/cedricziel/stube/issues/1831) · [Search](https://github.com/cedricziel/stube/issues/1832) |
| P1 | Complete shared shopping and chores | [Tasks](https://github.com/cedricziel/stube/issues/1830) |
| P1 | Manage access and browse a music library | [Administration](https://github.com/cedricziel/stube/issues/1835) · [Music](https://github.com/cedricziel/stube/issues/1836) |
| P1 | Find a family member's photos by name | [People in photos](https://github.com/cedricziel/stube/issues/2666) |

### When a workflow is ready

For each task, record the API operation, MCP tool or resource, web entry point and in-app entry point in its issue. Show that the same authorized person can finish on each surface and see the result from another. For example, complete a chore in Hub, see the next occurrence on the web and read the same due date through the API and MCP. Repeat with access revoked. Check failures and safe retries for changes.

A screen that sends someone to a terminal, an external editor or a separate browser session leaves the task open. System sign-in and step-up may use the platform browser and return to the same task in Stube. Keep local permissions and sensitive confirmations with the person who controls the device or server. For example, a phone grants camera access. All clients should explain a blocked backup and show when it resumes. Keep passwords and recovery secrets out of assistant inputs.

Merge small steps independently. A completed server change, an older closed issue or a documented exception alone cannot establish four-surface coverage. Keep the work open until each path has evidence. Physical device checks and the household trial still require real participants and devices.

P2 group collaboration follows evidence of household demand. Keep the original service intact during the trial.

## Keep using the apps your family knows

Check the [compatibility matrix](compatibility.md) before switching. It separates the operations Stube implements from what someone has verified in a particular app. A server test can replay a file save even while the check on a real laptop remains open.

[Track interoperability in #2635](https://github.com/cedricziel/stube/issues/2635) alongside the priorities above. Start with completing a shared task from another app, following a school calendar and syncing only changed entries. Next come invitations, music players, TV sign-in, network folders, office editing, portable photo metadata and finding Stube on the home network. These plans leave the household trial requirements in place.

## How to decide

Recruit ten consenting households whose devices and daily workflows are supported. Record platform exclusions and avoid extrapolating beyond them. Record counts out of ten for unaided setup, reconciled import, a second person's independent use, successful recovery and willingness to switch at day 30. Include withdrawals and reasons. Ask both people separately. Collect no file names or contents.

Expand the trial only if at least eight of the original ten households complete import, recovery, private sharing, independent second-person use and verified exit, and both people in each of those households independently choose Stube, with no unresolved data loss or unauthorized access. Either safety failure pauses rollout immediately. If fewer would switch, address the most common blocker and repeat before expanding scope. Never ask anyone to delete the original.

## Delivery order

The first three new proposals cover one previous save for the owner of a Home file, offline edits to existing documents in one Linux folder and a verified copy of one Nextcloud folder. New files and nested folders must also sync before recruitment. The trial tests a limited move, so a successful month alone cannot establish that a household can retire its whole Nextcloud installation.


### P0 · Recover household data after mistakes or server loss [#1592](https://github.com/cedricziel/stube/issues/1592)

Families need proof they can recover before moving their library. A second machine can replace a lost server and a member can undo an overwrite independently.

- **P0 · Set up a home server and verify its first scheduled backup** [#1593](https://github.com/cedricziel/stube/issues/1593). Install with Compose, invite a second person and confirm the scheduled backup reached separate storage. Disconnect the destination and show what failed and how to retry. [OpenSpec](../openspec/changes/distribution/proposal.md)
- **P0 · Restore a household onto a clean replacement server** [#1594](https://github.com/cedricziel/stube/issues/1594). Restore without the old host. Compare original bytes, albums and shares. Confirm a private file stays private and a corrupted backup is rejected. List excluded external media. [OpenSpec](../openspec/changes/distribution/proposal.md)
- **P0 · Recover an overwritten document from file history** [#1595](https://github.com/cedricziel/stube/issues/1595). Restore the prior contents from Files, keep the newer copy recoverable and deny history to unauthorized viewers. [OpenSpec](../openspec/changes/files-version-history/proposal.md)

### P0 · Trust Stube with everyday files and phone photos [#1596](https://github.com/cedricziel/stube/issues/1596)

A second household member needs to use Stube without relying on whoever installed it. Two people can keep working through interruptions and see what still needs attention.

- **P0 · Edit existing documents offline in one Linux laptop folder** [#1597](https://github.com/cedricziel/stube/issues/1597). Edit offline, reconnect and verify the result on a second device. Edit the same document on both devices and preserve both copies. Revoking access must stop transfers. [OpenSpec](../openspec/changes/desktop-folder-sync/proposal.md)
- **P0 · Sync new documents and nested folders before the trial** [#1598](https://github.com/cedricziel/stube/issues/1598). Create a new nested document on each device while offline and verify both appear after reconnecting. Show unsupported renames and deletions. Preserve conflicts and disclose which platforms work.
- **P0 · Prove automatic camera backup on iPhone** [#1599](https://github.com/cedricziel/stube/issues/1599). On a physical iPhone interrupt connectivity, lock the screen, resume and compare the saved photos and videos. Show skipped items, limited permissions and stale backup state. Record platform limits. [OpenSpec](../openspec/changes/mobile-apps/proposal.md)

### P0 · Move from Nextcloud without risking the original library [#1600](https://github.com/cedricziel/stube/issues/1600)

A household needs to try Stube while keeping the option to leave. Each participant can account for imported and excluded data, use Stube for 30 days and make an informed decision.

- **P0 · Preview and verify a trial import of one Nextcloud folder** [#1601](https://github.com/cedricziel/stube/issues/1601). Preview size and exclusions, interrupt the copy, resume without duplicates and reconcile every item. Stop if the destination becomes shared. Verify the source is unchanged and no old shares silently carry over. [OpenSpec](../openspec/changes/nextcloud-files-import/proposal.md)
- **P0 · Rebuild a private family share after a trial import** [#1602](https://github.com/cedricziel/stube/issues/1602). Invite one member to edit a copied folder, verify a third person cannot see it, then revoke access and confirm further reads and edits stop. [OpenSpec](../openspec/changes/files/proposal.md)
- **P0 · Take new work and photos back out of Stube after a trial** [#1603](https://github.com/cedricziel/stube/issues/1603). Without admin help export additions and edits including phone photos, compare bytes and open them outside Stube. Keep both versions on name conflicts. Report omissions and leave Nextcloud unchanged. [OpenSpec](../openspec/changes/verified-folder-exit/proposal.md) · [Export guide](files-export.md)
- **P0 · Run a 30-day switching trial with ten households** [#1604](https://github.com/cedricziel/stube/issues/1604). After all other P0 checks pass, record independent setup, assistance, missing data and day-30 decisions. Publish aggregate blockers only. Keep the original available. Count success only when both people independently choose Stube and the household completes import, recovery, private sharing, second-person use and exit. Require eight of ten and no unresolved loss or privacy incident to expand. [Pilot protocol](switching-trial.md) · [Household task cards](switching-trial-cards.md)

### P0 · Share family memories and collect files privately [#1605](https://github.com/cedricziel/stube/issues/1605)

Sharing a whole library to get a few holiday photos gives away too much. Participants contribute only what they choose and the owner can see and revoke access.

- **P0 · Collect holiday photos from multiple family members** [#1606](https://github.com/cedricziel/stube/issues/1606). Invite a contributor, see their name beside a photo, let them remove it and verify an unrelated private photo stays hidden. [OpenSpec](../openspec/changes/photos-album-contributors/proposal.md)
- **P0 · Request files from a guest and review active shares** [#1607](https://github.com/cedricziel/stube/issues/1607). Create an expiring upload-only request, collect two submissions and revoke it from a central list. Neither guest can list or retrieve submissions.
- **P1 · Find a family member's photos by name** [#2666](https://github.com/cedricziel/stube/issues/2666). Turn on face recognition for the household, name one person and open their photos. Verify another member sees only photos they may already see. Turn it off, delete all face data and confirm the photos remain. Keep processing on the home server. [OpenSpec](../openspec/changes/photo-intelligence/proposal.md)

### P0 Calendar, Contacts and Notes · P1 Tasks [#1608](https://github.com/cedricziel/stube/issues/1608)

Families coordinate across separate apps with different sharing rules. Two people coordinate a week using their usual phones and keep personal information private.

- **P0 · Share a calendar with the phone apps people already use** [#1609](https://github.com/cedricziel/stube/issues/1609). Share a recurring event, edit one occurrence across time zones and verify it on a second phone. Keep personal events private. Include calendar import and export. [OpenSpec](../openspec/changes/member-calendars/proposal.md)
- **P0 · Keep a shared address book alongside private contacts** [#1610](https://github.com/cedricziel/stube/issues/1610). [Two-phone drill](household-contacts.md) · [OpenSpec](../openspec/changes/member-address-books/proposal.md). Import contacts, update one shared number, verify it on another phone and export it. Exclude personal contacts.
- **P1 · Share shopping lists and assign recurring household chores** [#1611](https://github.com/cedricziel/stube/issues/1611). Check off an item on a second phone and verify both see it. Complete a recurring chore and show the next due date and assignee.
- **P0 · Keep shared notes and attachments readable offline** [#1612](https://github.com/cedricziel/stube/issues/1612). Open a saved note offline, edit it and reconnect without losing another edit. Export readable Markdown and attachments. [OpenSpec](../openspec/specs/files-offline-notes/spec.md) · [Guide](offline-directions.md)

### P0 · Find household paperwork and take action on it [#1613](https://github.com/cedricziel/stube/issues/1613)

Bills, receipts and memories are scattered across devices. A member finds a scanned invoice by its contents and can take action without exposing private records.

- **P0 · Scan and find a bill by its contents while keeping the original** [#1614](https://github.com/cedricziel/stube/issues/1614). Scan, recognize text locally, correct the suggested supplier and find the bill by a printed phrase. Export the original and exclude private results from other accounts. [OpenSpec](../openspec/changes/private-bill-scan/proposal.md) [Linux guide](private-bill-scan.md)
- **P0 · Search across family files, photos and plans in one place** [#1615](https://github.com/cedricziel/stube/issues/1615). Search for one trip, open a matching photo and document, and verify revoked results disappear from previews and counts. Add events and notes as available. [OpenSpec](../openspec/changes/search-and-activity/proposal.md)
- **P2 · Find a photo by describing what is in it** [#2667](https://github.com/cedricziel/stube/issues/2667). After people in photos works, search for a dog on the beach in German and English and open a matching photo. Verify private photos stay out of results and ordinary search still works with the feature off. [OpenSpec](../openspec/changes/photo-intelligence/proposal.md)
- **P2 · Ask an assistant about warranties and approve reminders** [#1616](https://github.com/cedricziel/stube/issues/1616). Find the source document, confirm a proposed reminder before saving and verify declining leaves no change. Keep manual use available with AI off. [Discovery proposal](warranty-reminders.md)

### P2 · Collaborate with guests and small groups [#1617](https://github.com/cedricziel/stube/issues/1617)

A club needs to edit documents without circulating copies. Two members can co-edit one document, discuss it and remove guest access.

- **P2 · Edit a shared document together and recover earlier work** [#1618](https://github.com/cedricziel/stube/issues/1618). Open the same file with an integrated office editor, save both edits, restore an earlier version and verify revoked users lose access.
- **P2 · Coordinate a group workspace with limited guest access** [#1619](https://github.com/cedricziel/stube/issues/1619). Invite a guest, mention them in a comment, verify notification preferences and remove access without exposing other groups. See the [volunteer rota exercise](group-workspace-discovery.md).

## What comes next

- **Recovery and portability.** Extend the first restore drill to guided upgrades, TrueNAS, storage limits and integrity checks, bulk undo, configurable history and a readable household export. Show the last verified restore separately from the last successful backup. Include originals, photo sidecars, calendars, contacts and notes as each becomes available.
- **Everyday access.** After Mac, expand desktop coverage to Windows and extend the Linux pilot. Add multiple selected folders and on-demand files. Show people what remains local when access ends. Keep Music working while other apps are open. Show Apple TV and the Linux pilot in German too; both are English today.
- **Household paperwork.** Test receipts, expiring contracts, duplicate detection and email intake after invoice retrieval works. Keep local intelligence optional. People must be able to complete the same work manually.
- **Group coordination.** Consider bookmarks, polls and forms when a pilot group needs them. Keep CalDAV and CardDAV available alongside the Stube calendar and address book. Keep ordinary tasks in General and camera backup in Photos.
- **Later bets.** Recipes, inventory, mail clients and calls need repeated demand. Revisit a marketplace when independent module authors need distribution. Defer custom office engines, mail hosting, password storage, enterprise compliance, broad automation and further shell customization.

## Build and share household apps

This longer-term direction keeps the current switching trial and P0/P1 priorities in place. Use a home inventory to test demand before committing to a dedicated inventory product. See [Stube Apps](apps.md) for the architecture, automation and independent publishing model.

1. **Keep one household inventory.** [Structured records](../openspec/changes/structured-records/proposal.md) supplies safe storage for [Tables](../openspec/changes/household-tables/proposal.md). Create typed columns on web, add a drill in Hub, find it through API and MCP and export a readable copy. Revoke access and repeat.
2. **Publish it to the launcher.** [Household apps](../openspec/changes/household-apps/proposal.md) lets a member open Home Inventory directly. Show that unpublishing preserves the original rows. Later, try saved views, forms and linked collections, then share an empty template with another household without copying private data.
3. **Automate one repeated task.** When a household needs it, connect a low-stock transition to an authorized shopping action. Prove retries create one item and revoked grants stop pending work before expanding to a workflow builder.
4. **Run an independent app.** A developer can build a Wasm module outside this repository and publish it with Stube's GitHub Actions. An administrator [installs a version from GitHub Releases](build-a-module.md) in the browser, with a review before each version, a way back and a restart without internet. The module works through REST and MCP. [`stube-inventory`](https://github.com/cedricziel/stube-inventory) is the first one.
5. **Discover community apps.** Add a `stube-contrib` catalogue when independent authors need discovery. Demonstrate that an unlisted author can still distribute directly and that a household can retain its data if a publisher leaves.

Only the linked increments have proposals. Track each household workflow in its owning issue before implementation, including cross-client evidence, denied access and safe retries.

## Planning boundaries

The linked proposals define first usable increments. Existing plans may cover only part of an issue. For unlinked product ideas, confirm the user problem and write a scoped change before implementation. Keep the issue open until its household demonstration succeeds. Split delivery by task group. The pilot measures adoption separately from engineering checks.
