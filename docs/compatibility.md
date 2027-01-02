<!-- Generated from docs/compatibility.yaml with npm run compatibility in website. -->

# Compatibility

Check your app or explore the [roadmap](roadmap.md).

## Apps and devices

**U** means unverified. **Fixture** marks a request replay in a server test. **—** means outside this workflow. DAV delta sync uses RFC 6578.

> **rclone warning:** With rclone 1.60.1 in generic WebDAV mode, plain `rclone copy` can report success and skip edits if file size stays the same. `--ignore-times` transfers every file again, including unchanged files. Do not rely on this command for backups.

> **Thunderbird tasks:** Enter the full `/dav/tasks/` address; finding it from the server name alone is untested. In a Stube build without [#3362](https://github.com/cedricziel/stube/pull/3362), changing or ticking off one week of a weekly chore in Thunderbird can make it lose its due date and assignee. Complete weekly chores in Stube until you update.

| App | Workflow | Discover | Sign in | Read | Write | Delta sync | Conflicts | Revoke | Evidence |
| --- | --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Apple Calendar | CalDAV events | U | U | U | U | U | U | U | — |
| Apple Contacts | CardDAV, vCard 3.0 | U | U | U | U | U | U | U | — |
| Apple Reminders | CalDAV VTODO | U | U | U | U | U | U | U | — |
| Thunderbird | CalDAV events | U | Verified | Verified | Verified | U | Verified | U | [Stube df641c22762c43c59efc1025096d91492cdd1cd9, app Thunderbird 153.9.0esr build 20261207181813, Debian 12.15 amd64, 2027-01-01](https://github.com/cedricziel/stube/issues/2635#issuecomment-8289166937) |
| Thunderbird | CardDAV contacts | U | Verified | Verified | Verified | U | Partial | U | [Stube 0872f674848d44833c34546da4bc7949f4ffa1c0, app Thunderbird 153.9.0esr build 20261207181813, Debian 12.15 amd64, 2027-01-01](https://github.com/cedricziel/stube/issues/2635#issuecomment-8284514734) |
| Thunderbird | CalDAV VTODO | Verified | Verified | Verified | Verified | U | U | Verified | [Stube f542fca65cc347fe4458efe76926380c9268f688, app Thunderbird 153.9.0esr build 20261207181813, Debian 12.15 amd64, 2026-12-31](https://github.com/cedricziel/stube/issues/2635#thunderbird-tasks-on-debian-12) |
| DAVx⁵ on Android | CalDAV events | U | U | U | U | U | U | U | — |
| DAVx⁵ on Android | CardDAV contacts | U | U | U | U | U | U | U | — |
| DAVx⁵ + Tasks.org | CalDAV VTODO | U | U | U | U | U | U | U | — |
| Stube Calendar | Public HTTPS ICS feed | — | — | U | — | — | — | — | — |
| Gmail / Google Calendar | iTIP over iMIP, invite and RSVP | — | — | U | U | — | — | — | — |
| Outlook | iTIP over iMIP, invite and RSVP | — | — | U | U | — | — | — | — |
| Finder | WebDAV files | U | U | U | Fixture | U | U | U | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube-files/tests/locks.rs#L418) |
| Windows Explorer | WebDAV files | U | U | U | Fixture | U | U | U | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube-files/tests/locks.rs#L431) |
| GNOME Files / GVfs | WebDAV files | U | U | U | Fixture | U | U | U | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube-files/tests/locks.rs#L446) |
| KDE Dolphin | WebDAV files | U | U | U | U | U | U | U | — |
| rclone | WebDAV files | — | Verified | Verified | Partial | U | U | Verified | [Stube 671dc9458a1a66cacb3cd13bd7c40e3e56f78a13, app rclone 1.60.1+dfsg-2+b5 (v1.60.1-DEV), generic WebDAV vendor other, Debian 12.15 amd64, 2026-12-31](https://github.com/cedricziel/stube/issues/2635#rclone-webdav-on-debian-12) |
| Cyberduck | WebDAV files | U | U | U | U | U | U | U | — |
| Finder | SMB 3.x folder mount | U | U | U | U | — | U | U | — |
| Windows Explorer | SMB 3.x folder mount | U | U | U | U | — | U | U | — |
| Collabora Online | WOPI spreadsheet editing | U | U | U | U | — | U | U | — |
| LibreOffice Calc | Local ODS round trip | — | — | U | U | — | — | — | — |
| Amperfy | OpenSubsonic playback | — | U | U | — | — | — | U | — |
| Stube TV on Apple TV | OAuth device grant | — | U | — | — | — | — | U | — |
| digiKam | Read exported XMP, IPTC and EXIF | — | — | Partial | — | — | — | — | [Stube 29a0cd00298646828b3a16de45887a61698a0e05, app digiKam 9.2.0 AppImage, reading of sidecar files turned on, Debian 12 amd64, 2027-01-02](https://github.com/cedricziel/stube/issues/2635#issuecomment-8311951314) |
| Stube Hub on iPhone | DNS-SD and mDNS to HTTPS sign-in | U | U | — | — | — | — | U | — |

## Standards and integrations

Implemented covers only the operation listed. Planned work is tracked in [issue #2635](https://github.com/cedricziel/stube/issues/2635).

| Protocol or format | Operation | Status | Evidence |
| --- | --- | --- | --- |
| WebDAV (RFC 4918) | Read, write and lock files | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube-files/tests/locks.rs) |
| CalDAV (RFC 4791) | Calendar events | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube/tests/calendar.rs) |
| CardDAV (RFC 6352) | Address books with vCard 3.0 | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube/tests/contacts.rs) |
| iCalendar (RFC 5545) | Import events from ICS files | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube/tests/calendar_import.rs) |
| XMP | Photo metadata sidecars | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube/tests/photos_sidecar_writers.rs) |
| CalDAV VTODO (RFC 5545) | Read, create and complete tasks in existing lists | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube/tests/task_phone.rs) |
| iCalendar subscriptions | Refresh a remote ICS feed | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube/tests/calendar_feed.rs#L318) |
| WebDAV Sync (RFC 6578) | Fetch only changed entries | Planned | — |
| iTIP and iMIP (RFC 5546 and 6047) | Email invitations and replies | Planned | — |
| CalDAV Scheduling (RFC 6638) | Invitations and availability | Planned | — |
| OpenSubsonic | Music playback | Planned | — |
| OAuth device grant (RFC 8628) | Approve TV sign-in by phone | Implemented | [Test](https://github.com/cedricziel/stube/blob/main/server/crates/stube-identity/tests/device_page.rs) |
| SMB 3.x | Mount a network folder | Planned | — |
| WOPI | Save edits from an office suite | Planned | — |
| XMP, IPTC and EXIF | Preserve metadata on photo export | Planned | — |
| DNS-SD and mDNS (RFC 6763 and 6762) | Find a server on the home network | Planned | — |
