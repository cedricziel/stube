# Delete a household for real, and undo a mistake

## Why

**Who benefits:** an owner who deletes their household, for example after a trial, and expects its photos, files and contacts to be gone (#2092).

**Today:** everybody loses access at once, but nothing is deleted. A run on a throwaway server with two made-up households showed it: all 142 tables with a `household_id` kept their rows, and every stored file stayed. The web dialog says that the data "is deleted for good". The cleanup was spread over ten changes, each with its own subscriber to an event that nobody publishes. 22 tables had no owner. Files would have gone at once and the rest after 30 days, so nobody could have been helped after a mistake.

**Smallest outcome:** 30 days after an owner deletes a household, nothing of it is left in the database or in Stube's storage. Until then, whoever runs the server can bring it back with one command.

**Proof:** two households with the same person and the same content. One is deleted and 30 days pass. Nothing of it is left, and the other is unchanged byte for byte.

## What changes

- A deleted household is kept for 30 days and then deleted by one daily job of the core.
- The job finds the tables in the database catalog. A table that a module adds later, or that belongs to a module that is no longer installed, is included.
- `stube admin deleted-households` lists the households that can come back. `stube admin restore-household <id>` brings one back.
- Deleting a household also revokes what would open it without a new sign-in: share links, app passwords, access tokens and open invitations. An undo does not bring them back.
- For a household deleted before this update, the 30 days start with the update.
- The dialog, in English and German, and the guide say this.
- No event `dev.stube.core.household.deleted`. The two subscribers that wait for it go.

This belongs in the core. Deletion crosses every module, and only the core may open a transaction for a household that nobody can sign in to. No new SDK surface: a module's rows are found in the catalog, and a module with data outside the database has `PurgeHook` already.

REST: `DELETE /api/v1/household` keeps its contract and revokes more. MCP: none. Deleting a household is a rare act of one owner that needs a fresh sign-in, so it has a documented `ParityExemption`. Web: **Admin → Household data**. Hub: missing, tracked in #1835. No standard describes the deletion of a tenant.

## Non-goals

- Deleting at once on request.
- Undo from the web or from Hub.
- Removing the household from existing backups, or from copies on the phones and computers of its members.
- Any change to accounts.
