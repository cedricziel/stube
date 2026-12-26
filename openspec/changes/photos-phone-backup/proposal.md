## Why

Someone away from their phone cannot tell if camera uploads stopped. Seeing new photos in the library says nothing about skipped videos or an interrupted scan (#1833).

## What Changes

Show the latest phone-reported counts and scan times on the same account across clients. On the web open Photos → Phone backups. In Stube Photos choose Account → Backup → Phone backups. Direct recovery to Backup on the source phone. Track missing paths and cross-client evidence in #1833. A synthetic interrupted run must show the same warning elsewhere until a newer successful run arrives.

## Capabilities

### New Capabilities

- `photos-phone-backup` records a private summary per enrollment.

## Impact

Photos owns GET and POST /api/photos/v1/phone-backups and photos_list_phone_backups. Only the phone publishes its ledger observation. No remote control, OS permission transfer, album changes or compatibility layer. HTTP uses RFC 9110 and RFC 9457. No standard defines this ledger.
