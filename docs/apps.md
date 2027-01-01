# Stube Apps

A family starts a list of tools in Tables. One person adds purchase dates and prices. Another opens **Home Inventory** from Hub to find the drill. Later they share the empty app with a neighbour, attach receipts from Files and set a reminder before a warranty expires.

This is a product direction. The [roadmap](roadmap.md#build-and-share-household-apps) separates proposed work from later experiments. The first demonstration ends when the second person edits the original inventory through the launcher.

## Open a published app link on the web

Opening an authenticated web link to a published table resolves the app through Tables and opens its original grid with your current role. The link is checked again when the window regains focus or visibility; a revoked or removed link shows **Not found** and clears the open rows. Readers stay read-only, while editors and owners keep their existing actions. Direct table links keep working when only the app link is removed.

## Open a published app link in Hub

Opening an authenticated Hub link to a published table resolves the app through Tables and opens its original grid with your current role. Hub checks the link again when the app returns to the foreground; a revoked or removed link shows **Not found** and clears the open rows, drafts and dialogs. Readers stay read-only, while editors and owners keep their existing actions. Direct table links keep working when only the app link is removed.

## Open published apps from the Hub launcher

Authorized household apps appear as tiles on Hub's **Home** only while Tables is enabled and you can read the table. Choosing one opens its original grid in the Tables section and keeps ordinary module navigation available. Entries live only in the session: signing out, switching households, a failed refresh or losing access clears them.

## Open published apps from the web launcher

Authorized household apps appear in **Launcher** with **Ctrl+K** or **Command+K** and as tiles on **Home** only while Tables is enabled and you can read the table. Choosing one opens its original grid in the Tables window, reusing an open Tables window so only one window shows it. Entries live only in the session: signing out, switching households, a failed refresh or losing access clears them, while ordinary module navigation stays available.

## Publish a table on the web

This flow works on the web, and from the Hub table grid as described below.

In Tables, open a table you own. Choose **Publish as app**, check the name and icon, then choose **Publish**. Everyone who can already see the table finds the app in their launcher. Publishing gives nobody new access.

On the web, open **Launcher** with **Ctrl+K** or **Command+K**, then choose the app or type its name. The app also appears as a tile on **Home**.

To remove it, open the same table and choose **Remove app**. Check that the confirmation shows the app’s chosen name, then confirm with **Remove app**. The app leaves launchers and its link stops working. The table, its rows and sharing stay unchanged. Publishing again creates a fresh app and link.

Only the table owner can publish or remove its app.

## Publish a table in Hub

In Hub, open a table you own in Tables. Choose **More actions** (⋮), then **Publish as app**, check the name and icon, then choose **Publish**. Everyone who can already see the table finds the app on **Home**. Publishing gives nobody new access.

To remove it, open the same table and choose **More actions**, then **Remove app**. Check that the confirmation shows the app’s chosen name, then confirm with **Remove app**. The app leaves Home and its link stops working. The table, its rows and its sharing stay unchanged. Publishing again creates a fresh app and link.

Only the table owner can publish or remove its app.

## What follows the data

| Concept | What it owns | What survives a change |
| --- | --- | --- |
| Collection | Typed fields, records and access grants | Renaming a column keeps its identity and values |
| View | Presentation, filters and order | Two views edit the same record |
| Household app | A launcher identity, name, icon and entry view | Removing the app preserves the collection |
| Template | A portable definition for creating an independent app | Editing a copy leaves the source untouched |
| Module | Executable behavior and domain rules | An upgrade preserves compatible records and grants |
| Workflow | A trigger, conditions and authorized actions | Renaming a field keeps references intact |

Publishing within a household, sharing a template and installing a module are three separate decisions. Publishing changes discoverability within existing grants. Sharing a template should start with an empty definition, excluding records, attachments, secrets, memberships and live automation credentials. Import should allocate fresh IDs, remap references and ask the recipient to bind any external resources.

## One storage contract

[Records](../openspec/changes/structured-records/proposal.md) gives modules a typed document store through the public SDK. The host supplies identity, transaction and household. It checks permissions, validates values, limits queries and records changes. Keep the contract expressible in WIT so an independently compiled guest can use the same operations. Specialized modules can keep their existing storage.

[Tables](../openspec/changes/household-tables/proposal.md) owns the experience of building a database. Start with user-managed columns and a grid. Add saved views, relations, forms and references to authorized Stube objects as households need them. Resolve a linked receipt under the viewer's current Files permissions. Sharing the row must never share the receipt implicitly.

A developer can also own a collection's schema and migrations. Keep those collections private to the module by default. Future exposure to Tables should be explicit, with writes routed through the owning module's authorized operations. A generic editor must preserve business rules. Maintain a readable export path even when a publisher disappears.

[Publish as app](../openspec/changes/household-apps/proposal.md) starts with one table. Later, a Garden app might combine Plants, Beds and Harvests under one launcher entry. Prefer declarative views that web and Hub can render accessibly. Evaluate isolated custom web interfaces separately. A server-side Wasm sandbox provides no protection from scripts running in a signed-in browser.

## From changes to workflows

A useful first automation would notice a pantry item crossing below its minimum and add one shopping item. A second edit while the stock remains low should add nothing.

1. Validate inputs and enforce invariants inside the write transaction. Commit the change and its CloudEvent together.
2. Evaluate the transition against the committed revisions. Reading only the latest row can miss a crossing. Specify how to retain or evaluate the necessary prior values before offering this trigger. Keep private cells out of general event payloads.
3. Dispatch through Jobs to an action contributed via the public SDK. Modules exchange events and global IDs. Workflows cannot call private module services.
4. Recheck the workflow actor's grants when executing. Deduplicate retries by trigger and action, bound recursive chains and show failures without disclosing protected values. Revoking access must stop pending work.

Future proposals should separate action discovery, a first trigger and condition, execution history and scheduled runs. Defer a general expression language until a real condition needs it.

## From independent repositories to stube-contrib

The long-term test is whether an independent author can ship a sophisticated app with its own UI, data, background jobs, search, events and MCP operations on an unmodified server. Grow the public SDK whenever a first-party module needs a missing capability.

1. **Develop locally.** An author can copy the inventory example, build a Wasm component from the WIT files and run it from a folder on their own server, as [Build a module](build-a-module.md) describes. A module can use Records and offer REST and MCP actions. A starter template and a local test host do not exist yet.
2. **Publish a release.** Stube hosts GitHub actions that build the component, run a server's check on it, and publish it with its manifest as an [immutable release](build-a-module.md#publish-it). The module's version, the module interface it needs and the server's version are independent. Templates with data and no code do not exist yet.
3. **Install directly.** An instance administrator names a repository and an exact version under [**Admin → Modules**](build-a-module.md#install-it). Stube fetches it in the background, compares the hash that GitHub reports, checks that the module can run and keeps its own copy, so restarts need no internet. A folder on the server serves offline use. There are no signatures by authors yet. They would only help if somebody takes over an author's GitHub account, and only if the author keeps a separate key safe. Until then, the protection is that an administrator approves every version, and that all versions of a module come from one repository.
4. **Approve execution.** Every version needs the approval of an instance administrator with a recent sign-in, who sees what each action can do and what a new version can do more. A module has no network, files, SQL or secrets, and its memory and running time are limited. Household managers turn an installed module on themselves. Stopping a module keeps its records.
5. **Recover safely.** An approved version starts with the next restart. A version that cannot run is left out, and the server still starts. The version before stays, so an administrator can go back without a download. Records have no versions: if an update deleted columns, going back does not restore them.
6. **Discover community work.** Once independent authors need discovery, use `stube-contrib` as a reviewed catalogue of publisher identities, repository locations and metadata. Generate a static index of validated releases. Authors keep their source and release cadence. Listing confers no runtime authority. Direct and offline installation remain available.

The distribution proof is a third party publishing two versions, a household installing the first, declining an expanded permission in the second and continuing to use and export its data. Signatures, key rotation and catalogue governance belong to later changes.

<!-- contributors -->

## Capture Hub household apps screenshots

From `clients/apps/general`, opt in to save real-widget renders of the launcher and published table flow with synthetic data in compact and wide layouts, in both Day and Evening themes:

```bash
HUB_APP_SHOTS=/tmp/apps-hub-shots flutter test --no-pub test/hub_household_apps_test.dart --plain-name opt_in_household_apps_shots
```

<!-- /contributors -->
