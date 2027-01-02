---
description: Keep a shared household inventory with typed columns and a saveable ZIP copy.
slug: tables
---

# Keep a household inventory

Tables is an optional app for lists that your household shapes with its own columns. A household owner or admin turns it on in web **Admin → Apps** with the **Tables** switch, or in Hub under **Settings → Modules** with **Turn on**. Open **Tables** on the web or select **Tables** in Hub. If you signed in to Hub before Tables was turned on, sign out and sign back in to request access.

A new table is private to you until you share it. Tables stores plain typed values. It has no formulas, attachments or saved views.

## Create a table and typed columns

1. Select **New table**, enter **Table name**. For the example use **Household inventory**. On the web the form opens in a dialog; in Hub it appears inline. Select **Create table**. **Only you see a table until you share it.**
2. A new table has no columns. Select **Add column**, enter **Column name** and choose **Text**, **Decimal**, **Date** or **Boolean**. On the web the **Add column** dialog has a **Type** list and an **Add** button; in Hub the editor appears inline with type chips and **Add**.
3. Add columns before entering rows. For the example use **Name** as **Text**, **Price** as **Decimal**, **Bought** as **Date**, **Insured** as **Boolean** and **Location** as **Text**.

A column keeps its type after it is created. When a table has columns, both clients put its column controls behind **Columns**. On the web **Rename table** is behind **More actions** (⋯); in Hub it is inside **Columns**. On an empty table there is no **Columns** toggle: the web shows its **Columns** section open with **Add column**, while Hub shows **Add column** and **Rename table** directly. Select **Add column** and use **Add** to add a column; select **Rename** beside a column and use **Save** to rename it. Existing values stay with the column. To change the table name select **Rename table**, enter **Table name** and select **Save**. Only the owner sees these controls.

## Add a drill and maintain rows

1. Select **New row**. The web opens a **New row** dialog; Hub opens a **New row** editor in place of the grid.
2. Fill the fields by their column labels. A **Boolean** column is a checkbox on the web and **Blank**, **Yes** or **No** in Hub. For the example enter **Name** Drill, **Price** 12.30, **Bought** 2027-01-05, **Location** Garage and tick **Insured** on the web or choose **Yes** in Hub.
3. Select **Add row**. Price keeps the exact decimal text 12.30.

When Stube is in German, numbers have a decimal comma and dates start with the day. The same row reads 12,30 and 05.01.2027. In Hub you also type a date that way, for example 5.1.2027. Leave out separators for thousands: enter 1234,50.

To change a row, select it, on the web or in Hub. With the keyboard on the web, go to its first value, which a screen reader calls **Open row Drill**, and press Enter. The editor is **Row details**. Change fields and select **Save**. Clear a text, date or decimal field to blank its cell. To delete a row select **Delete row**, then **Delete** to confirm or **Keep row** to keep it. Deleting cannot be undone.

To see changes from another person select **Refresh** or return to the window. In an open table **Refresh**, **Share** and **Export** are behind **More actions** (⋮, on the web ⋯) at the top. On the web the grid shows columns in order; in a narrow window it keeps the first column and lists the other values beneath each row. In Hub a narrow screen leads each row with its first filled value and lists the other values beneath it.

## Share, change a role or revoke access

Only the owner sees **Share**. Select **More actions**, then **Share**, to open **Share “Household inventory”**.

- To add someone on the web choose a member under **Person** and a role under **Access**, then select **Share**. In Hub choose the person and role chips, then select **Share**. A confirmed change closes **Share** in Hub; open it again to see the updated access.
- **Reader** can see and export the table. **Editor** can also add, change and delete rows. Only the owner can change the table name, columns or sharing.
- To change a role choose the new role under **Access for Robin** on the web or tap **Reader** or **Editor** beside Robin in Hub.
- To revoke access select **Remove access for Robin** on the web or the X beside Robin in Hub. When nobody else has access the dialog says **Only you can see this table.** Select **Done** on the web or **Close** in Hub.

If sharing fails to refresh, the dialog hides stale grants and Hub says who has access is unconfirmed. A refresh failure does not mean the table is private. Select **Reload** to read the table and sharing again. Reload only re-reads, it does not repeat the change.

After someone loses access, the table disappears for them on their next **Refresh** or when they return to the window. A save from an open row is refused and clears the open table. A saved ZIP stays on their device. If a member becomes a **Reader**, **New row** and owner controls disappear on refresh.

To watch a stock column and add a shopping item when it runs low, see [Add to the shopping list when stock runs low](workflows.md).

## Filter and sort rows

On the web the rows come first in a narrow window, such as on a phone: select **Filter and sort** to open the controls. What is set stays above the rows, such as **Price: 12.30**; select it to remove it.

Choose a column under **Filter column**, enter **Filter value** and wait briefly for the grid to update. Select **Clear filter** to show all rows again. A **Boolean** filter takes true or false. A **Date** field uses the date control.

On the web select a column heading to sort by it. Select the heading again to reverse. In a narrow window use **Filter and sort**, then **Sort by** and **Sort direction**. **Default order** is the original row order.

In Hub select **Filter**, choose a column chip, enter **Value** and select **Apply**. For a **Boolean** column choose **Yes** or **No** instead of entering a value. After applying, the chip names the column, such as **Filtered: Price**. Select **Clear filter** to remove it. Select **Sort**, choose **Default order** or a column, then **Ascending** or **Descending**, and select **Apply**. The chip then reads, for example, **Sorted: Price**.

Filtering and sorting apply on the server. The grid loads 50 rows at a time. More rows load as you scroll; Hub also shows **Load more**.

## Recover from a conflict or lost reply

If someone else changed the same row, table or sharing first, Tables keeps your input so you can review the newer version before acting again.

- On the web a stale row save says **Someone else changed this row** and offers **Reload**. Your typed values stay in the form. After **Reload**, fields you did not change show the saved values and a field that also changed shows a note such as **Now “Hammer” in the saved row.** Select **Save** again to apply your version, or **Cancel** to discard it.
- A stale delete or column save on the web also offers **Reload** and keeps your input for review before acting again.
- A stale share change refreshes the table and grants, shows the latest sharing settings and says **Someone else changed this table.** Then try again.
- In Hub a stale row or schema change keeps your typing and offers **Reload latest**. Choosing **Reload latest** loads the latest saved table or row, so enter your change again if it was not kept. Then try the change again with **Add**, **Save** or **Delete row**, or select **Cancel**.

If the web cannot confirm a change, the dialog offers **Try again** and repeats the same change with the same retry key while keeping your fields. If it says a change is too old to repeat, check the table, rows or sharing before saving again because it may have worked. If Hub says it could not save, retrying an unchanged new table or new row in the same open form reuses the same request for up to 23 hours. Changing values or reopening the form creates a new request and can duplicate a save that already reached the server. Select **Refresh** and check the table or rows before retrying after that time, after changing values or after reopening.

## Export a copy

Select **More actions**, then **Export**, on any table you can see. The **Export “Household inventory”** dialog says the whole table is included, even rows hidden by a filter, and saved copies stay on the device after access is revoked. Select **Save ZIP** on the web to save `Household inventory.zip`. In Hub select **Export** again in the dialog and choose where to save the ZIP.

The ZIP has two files, `schema.json` and `rows.jsonl`. `schema.json` holds the format version, the table details and the ordered columns with stable IDs, names and types. `rows.jsonl` holds one JSON object per line with each row's ID, revision and cells keyed by column ID. Values keep their type. Decimals keep the written digits, dates use ISO text, Boolean is true or false and blank cells are left out. The archive is one consistent snapshot of all rows, not only the filtered page. Make a new export after later changes.

To take all tables that you own at once, open **Settings → My data** on the web and select **Export my data**. The archive has the same two files for each of them, in the folder `tables`.

An approved assistant with the `tables_read` tool gets a `stube:tables:collection:<uuid>` link for the same ZIP. MCP `resources/read` returns it as an `application/zip` blob up to 4 MiB. For a larger table use **Export** in web or Hub, which streams from the server.

## Check access

If a table is hidden or your access is revoked, **Tables** leaves it out. Requests for that table answer the same **Not found** as a missing table. A role change or revocation takes effect on refresh.

<!-- contributors -->

## Contributor checks

The user steps above follow labels in `server/crates/stube-tables/web/src`, `clients/apps/general/lib/modules/tables.dart`, `tables_share.dart`, `tables_export.dart` and `tables_copy.dart`.

Run the focused checks with workspace dependencies and Playwright Chromium installed.

```sh
cargo test -p stube --test tables
pnpm exec vitest run --project tables
(cd clients/apps/general && flutter test test/tables_hub_test.dart)
```

The two-member live proof passed separately against a disposable server. `scripts/live-server.py` enrols Alex, enables Tables through the household admin route, signs Alex back in for a session with Tables scopes and then invites Robin. After `make web && cargo build -p stube`, run from the repository root.

```sh
STUBE_LIVE_HOST=localhost STUBE_LIVE_MEMBERS=2 STUBE_LIVE_TABLES=1 \
  python3 scripts/live-server.py target/debug/stube -- \
  pnpm exec vitest run --project module-host-page-e2e \
  clients/packages/stube_module/web/e2e/tables-live.test.ts
```

`tables-live.test.ts` renders the real web shell in Playwright Chromium at 1100 × 900 as the owner and spawns `flutter test test/tables_live_test.dart` in `clients/apps/general` with `STUBE_TABLES_HUB_SIGNALS`. That Dart test mounts the native `TablesModule` in a 390 × 844 Flutter widget test with a `HubNativeContext` and Robin's Hub token. It is not the full Hub app or a wide layout, and it is not a device or a simulator. The run covers the shared schema and rows, REST and MCP parity, editor and reader denials and revocation. It does not cover retries, conflict recovery, scope denial, a successful ZIP download, the OS save sheet, full app accessibility or large streaming exports. Retries, conflicts, scope denial and web ZIP saves are covered by the focused tests named in `openspec/changes/household-tables/design.md`; the OS save sheet, full accessibility and visual review, and large streaming exports remain unproven by these checks. Server checks, the `verify` skill, full `make check` and CI results belong in PR evidence and are not claimed here.

<!-- /contributors -->
