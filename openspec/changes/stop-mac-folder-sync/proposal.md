# Stop one Mac folder from another client

## Why

A member away from a Mac can see only the last report for a Home folder. Two Macs overwrite that observation. Settings can end a whole sign-in, but the member cannot tell which pairing checked in or stop just that folder. For [#1824](https://github.com/cedricziel/stube/issues/1824), let them match a Mac by a code shown in Hub, request a stop from their phone and see when Hub acknowledges it. Their other Mac keeps syncing and both retain local files.

## What Changes

- In Files folder details on the web and inside Hub on iPhone, iPad and Mac, list reported Mac pairings and confirm a stop for one. Mac Settings → Offline folder shows the matching code. Keep Settings → Sessions and devices for signing out an entire grant.
- Under `/api/files/v1/folders/{id}/sync-pairings`, add GET on the collection and POST `/{pairing}/stop` for the member, mirrored by `files_sync_pairings` and `files_stop_sync_pairing`. Add POST `/{pairing}/contact` for Hub observations only.
- An updated Mac checks before transferring and honors the request when reachable. Show pending until it reports local disconnect. Use RFC 9110 HTTP semantics and RFC 9457 problems. There is no standard for this client observation.

## Capabilities

### New Capabilities

- `mac-sync-control` covers private identification, stop requests and Mac acknowledgement.

### Modified Capabilities

None. The existing aggregate sync report stays unchanged.

## Impact

Files module, generated client, Files web UI and Hub only. No identity or SDK extension, remote wipe, device attestation, background daemon, Linux change or compatibility adapter. This does not revoke file access, cancel bytes already in flight or control older clients. Keep broader revocation and physical-device evidence open on #1824.
