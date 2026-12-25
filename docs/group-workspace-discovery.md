# Can a volunteer review one club rota privately?

**P2 discovery for [#1619](https://github.com/cedricziel/stube/issues/1619).** A household member who organises a club wants a volunteer to check Saturday's shift. Sending a copy loses the connection to the current rota and leaves a copy the organiser cannot revoke. Would a mention on the shared file let the volunteer find the right shift without exposing another group's work?

Keep this on hold until the [household trial meets its expansion criteria](roadmap.md#how-to-decide) and households describe a recurring need that ordinary private sharing leaves unmet. Ask what went wrong the last time they coordinated a shift, whether the volunteer needs to reply in Stube and who may see the club directory. Record the unmet task and visibility needs without names or contents. If a normal share suffices, stop. No household evidence or working mention flow is claimed here.

## Where a guest fits

Use a club household separate from the organiser's family. One existing Files folder shared with one group is the workspace. The organiser owns the folder, administers the household and manages the group. The volunteer needs to read a question, with no right to change the rota.

Check the [guest role](../openspec/changes/identity/specs/accounts/spec.md) **before inviting anyone**. Guests can list household members' names and roles. [Shares to everyone](../openspec/changes/authorization/specs/sharing/spec.md) include guests. If the directory must be private or other groups' work is accessible to every guest, stop. Hiding items in a picker cannot supply that isolation. A [Files link](../openspec/changes/files/specs/files-sharing/spec.md) gives read access but supplies no named recipient with an inbox.

## One future acceptance exercise

Use synthetic accounts and files. In the club household, share the Kitchen folder with Kitchen as viewer and the Finance folder with Finance alone. Put the rota in Kitchen. Give the volunteer no other path to either folder. Keep a second household as a control. Configure a test push subscription and verified test mailbox with local delivery sinks so disabled channels can be checked without contacting anyone.

1. **Invite.** The organiser sends an expiring, single-use guest invitation. After acceptance the volunteer sees neither folder. The organiser adds the volunteer to Kitchen. They can now open the rota through the group share, but cannot edit or reshare it. A volunteer trying to add another member fails.
2. **Mention.** The volunteer enables in-app mentions only. The organiser comments “@Sam, can you check Saturday?” on the rota. Sam gets one inbox item that opens the question on that file. Retrying the same submission produces no duplicate. No push or mail goes out. With all mention channels off, a second question stays readable on the file and produces no alert.
3. **Check isolation.** Throughout, Sam cannot discover Finance by group lookup, browsing, search, activity, suggestions or a guessed file or comment link. Try mentioning a Finance-only reader without rota access by pasting their ID. They receive nothing and gain no access. Repeat with an account from the control household. Neither attempt discloses a private group affiliation.
4. **Remove.** Enable in-app and push mentions and verify one mention reaches the test subscription. Hold the next push delivery job. The organiser removes Sam from Kitchen. In the still signed-in session, retry the file, comment and old inbox link. All deny access immediately. Release the job and verify the push count stays at one. The earlier inbox item has generic text and a null subject. Resync drops the rota. Other Kitchen readers retain access. Finish by removing the guest from the club household and checking its old token fails while the other household is unaffected.

Group removal withdraws only that grant. Repeat with a separate direct viewer share and verify it survives group removal. The organiser must account for independent grants before claiming access ended. No removal can recall bytes already downloaded.

## Scope of a possible OpenSpec change

If demand supports this exact exercise, scope a Files comment by the owner and a mention of an existing reader. Keep the comment under the file's current visibility. Reuse [group membership and sharing](../openspec/changes/authorization/specs/sharing/spec.md), [permission checks and ACL epoch](../openspec/changes/authorization/specs/permission-checks/spec.md), [notification preferences](../openspec/changes/notifications-and-outbound/specs/notification-preferences/spec.md) and the [recipient inbox](../openspec/changes/notifications-and-outbound/specs/notifications/spec.md).

A guest can remain a household member after losing file access. Checking membership alone at delivery misses this case. Keep alert text generic, recheck access before delivery and resolve the file and comment only with current permission. Specify the same allowed and denied outcomes over REST and MCP before implementation.

Leave replies, co-editing [#1618](https://github.com/cedricziel/stube/issues/1618), a new workspace type and changes to household roles outside this exercise. Keep #1619 open until the journey works and the isolation checks pass.
