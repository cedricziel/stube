# Organize household tasks

Open **Tasks** on the web. Everyone in the household except guests can read and edit all lists. Shopping and Chores keep their existing tasks. You can rename either one.

1. Choose **New list**, type a name such as **Summer trip** and select **Create**.
2. Enter **Pack sunscreen** in **Task** and press Enter or select **Add**.
3. In the same list, enter **Water the plants**, select **Repeat weekly**, choose the first due date and a household member, then select **Add**.
4. Switch lists in the sidebar or use the list picker at the top of a narrow window. Select **Rename** to change the current list’s name.

## Finish a task

Select **Complete**. A one-time task moves to **Completed**. Choose **Undo** to put it back.

A weekly task stays on the list. Its due date advances one week from the displayed date, even if you were late. The same person stays responsible. If the task says **Unassigned**, **Complete and take over** records this occurrence and assigns the next one to you.

Changes appear when you return to the window or select **Refresh**. If a reply is lost, use **Retry** in the same tab. If someone else changed the task, check the refreshed list before acting again. If refresh fails, reconnect and select **Refresh** before relying on the list.

## Browser checks

Run `pnpm exec vitest run --project tasks` with the workspace dependencies and Playwright Chromium installed. The tests cover creating and renaming lists, mixing one-time and weekly tasks, and retrying after a lost reply.

The same Chromium command above exercises two simulated sessions. Alex assigned Bins to Sam for 2026-12-29. Sam completed it and both views showed Sam and 2027-01-05 after refresh. A separate denial test cleared the member picker. These are browser fixtures, with no physical device or deployment involved.

## Use Tasks in Stube Hub

Sign in on a server with Tasks enabled. If you signed in before Hub supported Tasks, sign out and sign back in to request access. Select **Tasks** in Hub.

- Enter an item and tap **Add**. Use **Buy** or **Undo** beside the item.
- Use **Retry** after an uncertain change and **Refresh** to see someone else’s work.

For a device check, use distinct members on two phones. Add Milk on one and buy it on the other. Refresh the first and confirm **Undo**. Remove the second account’s access and refresh there. Check that items disappear. Compare with the web list and authorized Tasks tools for the first member. Record the device versions and results separately.
