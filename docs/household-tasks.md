# Shop together

Sign in to the same household on each phone and open **Tasks** in the web app. Everyone in the household except guests can read and change the list.

1. Enter **Milk** in **Item** and tap **Add**. Wait for Milk to appear.
2. On the other phone, open **Tasks** or tap **Refresh**. Tap **Buy** beside Milk when you put it in the basket. Look for **Bought**.
3. On the first phone, come back to the tab or tap **Refresh** to confirm the purchase. Tap **Undo** to correct a mistake. Bought items stay on the list.

The list doesn’t update continuously. If a change is uncertain, use **Retry** in the same tab so the request keeps its original key. If someone else changed the item, check the refreshed list before acting again. If refresh fails, reconnect and tap **Refresh** before relying on the list.

## Synthetic check

Run `pnpm exec vitest run --project tasks` with the workspace dependencies and Playwright Chromium installed. In a 360 × 740 Chromium viewport, two mounted sessions with distinct test accounts shared a simulated list. Alex added Milk, Sam marked it bought and Alex saw **Undo** after refreshing. Separate tests exercised a lost reply and denied access. This check uses synthetic responses. Physical phones and a live household remain unverified.

## Assign a weekly chore

In **Tasks**, choose **Chores**. Enter the chore, choose the first due date and select a household member under **Assigned to**. Tap **Assign weekly**. Check the name and date beside the chore.

Tap **Complete** when the work is done. The due date advances one week from the displayed date, even if you were late. The same person stays responsible. If the chore says **Unassigned**, **Complete and take over** records this occurrence and assigns the next one to you. Refresh on the other phone to confirm.

The same Chromium command above exercises two simulated sessions. Alex assigned Bins to Sam for 2026-12-29. Sam completed it and both views showed Sam and 2027-01-05 after refresh. A separate denial test cleared the member picker. These are browser fixtures, with no physical device or deployment involved.

## Use Tasks in Stube Hub

Sign in on a server with Tasks enabled. If you signed in before Hub supported Tasks, sign out and sign back in to request access. Select **Tasks** in Hub.

Named lists require a server build with [the Tasks list API (#1921)](https://github.com/cedricziel/stube/pull/1921). On older servers, Hub shows the original shopping items and weekly tasks together. You can still add and complete tasks.

On a server with named lists, choose a list at the top. Existing shopping items and chores stay in their original lists. Each list can hold both simple and weekly tasks.

- Tap **New list**, enter up to 80 characters and tap **Create**. Use **Rename** and **Save** to change the selected list’s name.
- Enter a task and tap **Add**. Tap **Done** to move it to **Completed** below the open and weekly tasks. Tap **Undo** to return it to its original position.
- For a weekly task, enter the task, select **Repeat weekly**, enter the first due date (YYYY-MM-DD) and choose **Assigned to**. Tap **Add**. The next task starts without a repeat schedule. Tap **Complete** beside a weekly task to see its next date.
- Use **Retry** after an uncertain change and **Refresh** to see someone else’s work.

For a device check, use distinct members on two phones. Create a list called Home, add Milk, then select Home on the other phone and mark Milk done. Refresh the first and confirm **Undo**. Assign Bins to Sam for 2026-12-29 in Home. Rename Home to Household, refresh the second phone and complete Bins there. Check that both show Sam and 2027-01-05 after refresh. Remove the second account’s access and refresh there. Check that names and items disappear. Compare with the web list and authorized Tasks tools for the first member. Record the device versions and results separately.

From `clients/apps/general`, run `flutter test test/tasks_tab_test.dart` for the native Hub check. It uses the real module shell and a simulated server, including lost responses, a stale purchase and revoked access. The two-phone check above still needs physical devices.
