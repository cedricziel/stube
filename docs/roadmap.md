# A home cloud a family can switch to

Start with households using Nextcloud for files and photos. The decision we want to earn is whether both the person running the server and someone else in the house would keep using Stube after a month.

**P0 protects the trial.** Start with a verified backup and a clean restore. File history precedes two-way sync rollout. Phone checks and import previews can proceed independently. Run the pilot only after all other P0 outcomes pass. Keep the old service intact.

**P1 earns daily use.** Finish sharing first, then Calendar, Contacts, Tasks, Notes and searchable paperwork. **P2 extends to groups** after household demand is clear. Order within a priority indicates preference. These are proposed outcomes without delivery dates. Existing MVP commitments continue.

## How to decide

Recruit ten consenting households. Record counts out of ten for unaided setup, reconciled import, a second person's independent use, successful recovery and willingness to switch at day 30. Include withdrawals and reasons. Ask both people separately. Collect no file names or contents.

Proposed threshold for expanding the trial: at least eight households would switch, with no unresolved data loss or unauthorized access. Either safety failure pauses rollout immediately. If fewer would switch, address the most common blocker and repeat before expanding scope. Never ask anyone to delete the original.

## Delivery order


### P0 · Recover household data after mistakes or server loss

Families need proof they can recover before moving their library. A second machine can replace a lost server and a member can undo an overwrite independently.

- **P0 · Set up a home server and verify its first scheduled backup**. Install with Compose, invite a second person and confirm the scheduled backup reached separate storage. Disconnect the destination and show what failed and how to retry. [OpenSpec](../openspec/changes/distribution/proposal.md)
- **P0 · Restore a household onto a clean replacement server**. Restore without the old host. Compare original bytes, albums and shares. Confirm a private file stays private and a corrupted backup is rejected. List excluded external media. [OpenSpec](../openspec/changes/distribution/proposal.md)
- **P0 · Recover an overwritten document from file history**. Restore the prior contents from Files, keep the newer copy recoverable and deny history to unauthorized viewers. [OpenSpec](../openspec/changes/files-version-history/proposal.md)

### P0 · Trust Stube with everyday files and phone photos

A second household member needs to use Stube without relying on whoever installed it. Two people can keep working through interruptions and see what still needs attention.

- **P0 · Keep a chosen laptop folder in sync through offline edits**. Edit offline, reconnect and verify the result on a second device. Race another edit and preserve both copies. Revoking access must stop transfers. [OpenSpec](../openspec/changes/desktop-folder-sync/proposal.md)
- **P0 · Prove automatic camera backup on iPhone and Android**. On physical phones interrupt connectivity, lock the screen, resume and compare the saved photos and videos. Show skipped items, limited permissions and stale backup state. Record platform limits. [OpenSpec](../openspec/changes/mobile-apps/proposal.md)

### P0 · Move from Nextcloud without risking the original library

A household needs to try Stube while keeping the option to leave. Each participant can account for imported and excluded data, use Stube for 30 days and make an informed decision.

- **P0 · Preview and verify a trial import of one Nextcloud folder**. Preview size and exclusions, interrupt the copy, resume without duplicates and reconcile every item. Verify the source is unchanged and no old shares silently carry over. [OpenSpec](../openspec/changes/nextcloud-files-import/proposal.md)
- **P0 · Run a 30-day switching trial with ten households**. After recovery, sync, phone and import checks pass, record independent setup, assistance, missing data and day-30 decisions. Publish aggregate blockers only. Keep the original available.

### P1 · Share family memories and collect files privately

Sharing a whole library to get a few holiday photos gives away too much. Participants contribute only what they choose and the owner can see and revoke access.

- **P1 · Collect holiday photos from multiple family members**. Invite a contributor, see their name beside a photo, let them remove it and verify an unrelated private photo stays hidden. [OpenSpec](../openspec/changes/photos-album-contributors/proposal.md)
- **P1 · Request files from a guest and review active shares**. Create an expiring upload-only request, collect two submissions and revoke it from a central list. Neither guest can list or retrieve submissions.

### P1 · Coordinate household schedules and everyday work

Families coordinate across separate apps with different sharing rules. Two people coordinate a week using their usual phones and keep personal information private.

- **P1 · Share a calendar with the phone apps people already use**. Share a recurring event, edit one occurrence across time zones and verify it on a second phone. Keep personal events private. Include calendar import and export.
- **P1 · Keep a shared address book alongside private contacts**. Import contacts, update one shared number, verify it on another phone and export it. Exclude personal contacts.
- **P1 · Share shopping lists and assign recurring household chores**. Check off an item on a second phone and verify both see it. Complete a recurring chore and show the next due date and assignee.
- **P1 · Keep shared notes and attachments readable offline**. Open a saved note offline, edit it and reconnect without losing another edit. Export readable Markdown and attachments.

### P1 · Find household paperwork and take action on it

Bills, receipts and memories are scattered across devices. A member finds a scanned invoice by its contents and can take action without exposing private records.

- **P1 · Scan and find a bill by its contents while keeping the original**. Scan, recognize text locally, correct the suggested supplier and find the bill by a printed phrase. Export the original and exclude private results from other accounts.
- **P1 · Search across family files, photos and plans in one place**. Search for one trip, open a matching photo and document, and verify revoked results disappear from previews and counts. Add events and notes as available. [OpenSpec](../openspec/changes/search-and-activity/proposal.md)
- **P2 · Ask an assistant about warranties and approve reminders**. Find the source document, confirm a proposed reminder before saving and verify declining leaves no change. Keep manual use available with AI off.

### P2 · Collaborate with guests and small groups

A club needs to edit documents without circulating copies. Two members can co-edit one document, discuss it and remove guest access.

- **P2 · Edit a shared document together and recover earlier work**. Open the same file with an integrated office editor, save both edits, restore an earlier version and verify revoked users lose access.
- **P2 · Coordinate a group workspace with limited guest access**. Invite a guest, mention them in a comment, verify notification preferences and remove access without exposing other groups.

## What comes next

- **Recovery and portability.** Extend the first restore drill to guided upgrades, TrueNAS, storage limits and integrity checks, bulk undo, configurable history and a readable household export. Show the last verified restore separately from the last successful backup. Include originals, photo sidecars, calendars, contacts and notes as each becomes available.
- **Everyday access.** Expand sync to Windows, macOS and Linux, multiple selected folders and on-demand files. Show people what remains local when access ends. Keep Music working while other apps are open.
- **Household paperwork.** Test receipts, expiring contracts, duplicate detection and email intake after invoice retrieval works. Keep local intelligence optional. People must be able to complete the same work manually.
- **Group coordination.** Consider bookmarks, polls and forms when a pilot group needs them. Use existing phone apps for calendars and contacts through CalDAV and CardDAV. Keep ordinary tasks in General and camera backup in Photos.
- **Later bets.** Recipes, inventory, mail clients and calls need repeated demand. Revisit a marketplace when independent module authors need distribution. Defer custom office engines, mail hosting, password storage, enterprise compliance, broad automation and further shell customization.

## Planning boundaries

The linked proposals define first usable increments. Existing plans may cover only part of an issue. For unlinked product ideas, confirm the user problem and write a scoped change before implementation. Keep the issue open until its household demonstration succeeds. Split delivery by task group. The pilot measures adoption separately from engineering checks.

