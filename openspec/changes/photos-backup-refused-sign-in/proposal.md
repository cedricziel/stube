# A refused sign-in stops the backup and says why

## Why

Someone whose server keeps refusing a freshly refreshed sign-in, for example because its clock is wrong, sees photos waiting with no reason. Each run resends every upload four times, and a second refused request can sign the person out.

## What Changes

- A backup run refreshes and resends once. If the fresh sign-in is refused too, the whole run stops. Nothing is marked failed or left out and no attempt is used.
- A refused backup request never signs the person out. A refresh the server refuses still ends the session.
- The Backup page says in English and German that the server did not accept the sign-in, that nothing is lost and what to do. The next run tries again.
- The iOS background upload does the same, with one resend per wake.

Non-goals: the rest of the app keeps its sign-in handling; no change to the shared API client; no hold that the person has to clear.

This belongs in the Photos app, not in the core. It adds no REST endpoint and no MCP tool, and needs no web entry point. It follows RFC 9457 problems as the server already sends them.

## Who benefits

A person backing up their phone reads why nothing arrives, and stays signed in. Proof: a run against a server that refuses every append makes two appends and one refresh, and the Backup page names the reason.

## Capabilities

### New Capabilities

- `photos-backup-refused-sign-in`: what a backup does when the server refuses a refreshed sign-in.

## Impact

`clients/apps/photos` only.
