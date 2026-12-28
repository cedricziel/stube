# Can both of us keep using Stube after 30 days?

**Planning only.** This is a blank protocol for [#1604](https://github.com/cedricziel/stube/issues/1604).
Keep the issue open for the actual household demonstration. The trial covers
one copied Nextcloud folder and new work. Even a successful month cannot
establish that a family can retire its entire Nextcloud installation.

## Before recruitment

The coordinator checks the candidate build against the [P0 demonstrations](roadmap.md#delivery-order).
Require evidence for **every** other P0 outcome before approaching anyone.

- [ ] Recovery (#1592–1595) covers scheduled backup to separate storage,
      failure and retry, clean replacement restore with permissions intact,
      rejection of corruption and member recovery of a previous save.
- [ ] Everyday use (#1596–1599) covers offline edits, conflicts, revocation,
      new documents and nested folders in both directions, plus interrupted
      camera backup on physical iPhones. Android camera backup has not been checked on a physical phone, so exclude households that depend on it.
- [ ] Moving in and out (#1600–1603) covers a private, resumable, reconciled
      copy, selective sharing and revocation, and verified export without admin help.
- [ ] Sharing (#1605–1607) covers selected album contributions and expiring
      guest uploads, including revocation and isolation of private items.
- [ ] Calendar and Contacts (#1609–1610) cover a recurring event across time
      zones and a shared address book on two phones. Private entries stay private.
- [ ] Every P0 workflow in [#1823](https://github.com/cedricziel/stube/issues/1823)
      has evidence for API, MCP, web and in-app use, including denied access.

List supported devices, platforms, workflows and known exclusions from those
checks. A proposal or passing build alone cannot tick a box. For example,
the [first desktop scope](../openspec/changes/desktop-folder-sync/proposal.md)
only covers existing documents. Screen both people's everyday needs against
the list. Tally unsupported platform or workflow exclusions separately, without
device details. Draw conclusions only for the supported scope.

## Consent before setup

Give each person the [task cards](switching-trial-cards.md) and this protocol.
Name a coordinator and provide a private way to stop or report a concern
independently of the installer. Explain who can administer the trial server,
what will be copied, exclusions, risks of loss or exposure, the fallback and
the scoring and deletion rules below. Let each ask questions privately.

Ask each separately, “Do you freely agree to try this for 30 days and let
the coordinator use your task marks and private choice as described here?”
Require two explicit yeses. Silence, uncertainty or a proxy answer means
do not start. Limit copying and sharing to material everyone affected has
agreed to include. Use disposable examples for mistakes and access checks.
Keep Nextcloud intact, accessible and outside the sync target throughout.
Keep independent copies of new work too.

Fix the cohort at ten consenting Nextcloud households, each with an installer
and a second member using separate accounts. No replacements after enrollment.
Either can skip a task or withdraw without explanation. On withdrawal end
that household's participation, offer safe export and revoke trial access
after preserving work. Erase its marks and choices. Keep only an anonymous
withdrawal tally and, if volunteered, a broad reason. Never require an exit
exercise to leave.

## Stop first

**Anyone can halt the trial.** Suspected loss, unexplained missing or changed
data, unexpected visibility or access after revocation pauses the entire
rollout immediately, including enrollment and scoring. An agreed exclusion
is different from a missing item. If backup, source access or safe export
fails, stop affected work and check for loss before continuing.

1. Stop copying and sync. Restrict exposed access, preserve originals and
   unsynced work locally, and fall back to Nextcloud. Avoid overwriting
   either copy. Report only the category through the private channel.
2. The coordinator keeps a separate open safety flag even if someone leaves.
   The operator checks recovery against independent copies and repeats the
   failed permission check with disposable data. Keep evidence local.
3. Resume only after the cause is fixed, affected people confirm safety,
   the relevant P0 check passes again and both people opt back in for each
   continuing household. If safety cannot be confirmed, keep rollout blocked.
   A shortened or interrupted run cannot stand in for 30 days of use.

## Private scoring sheet

Use one locally protected row per household. Only the coordinator sees the
combined marks. Keep the private response channel separate from the sheet.
Use a random slot, two consent ticks and the following fields.

| Field | Allowed marks |
| --- | --- |
| Setup | Unaided / helped / incomplete |
| Import, recovery, private share, independent member use, verified exit | Per card, pass / incomplete / skipped |
| Help | Per card, none / installer / coordinator / other |
| Data check | Reconciled / known exclusions only / unexplained gap |
| Full 30 days | Yes / no |
| Installer choice and member choice | Separately, Stube / Nextcloud / unsure / unanswered |
| Main blocker | Setup / import / sync / backup / recovery / sharing / exit / other / none |

Record help even if a retry succeeds. Using published instructions alone
counts as unaided. Coaching or taking over invalidates an independent task.
Mark a card incomplete if any required check lacks evidence. Tally missing
data when first observed even if later recovered. Keep only counts of
affected households, never item details.

At day 30, after exit, collect each answer privately before discussion.
Do not reveal one person's answer to the other. Count each field separately
out of the original ten, including unaided setup, assistance, missing data,
each card, each role's Stube choices, joint choices and withdrawals.
Withdrawn slots contribute no successes. Never divide by finishers.

**Count one success** only for a full month with all five cards passed,
no unexplained gap and two independent Stube answers in the same row.
Setup assistance alone does not disqualify a household. Missing answers,
split choices and withdrawals cannot qualify.

- Expand only at eight or more successes out of ten **and** zero unresolved
  loss or privacy incidents anywhere in the trial. A safety stop overrides
  every score.
- Below eight, address the most common blocker and repeat before expanding.
  For example, eight joint choices and eight verified exits could overlap
  in only six households. Even with all other checks passed, that would fail.

Keep names, contact details, filenames, paths, contents, hashes, screenshots,
logs and free text out of scoring. Delete individual records and private
responses after tallying or on cancellation. Retain only internal totals and
the safety status. Publish **aggregate blockers only**. Count each household
once for its main blocker. Suppress categories reported by fewer than three
households and any totals or breakdowns that would reveal them by subtraction.
Publish nothing if no category is safe. Never publish household rows, quotes,
choices, incident narratives or device combinations.
