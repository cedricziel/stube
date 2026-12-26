## 1. Check a folder through REST and MCP

- [x] 1.1 Start with failing sync_report_parity for missing, conflict, stale, denied and replayed reports. Add the Files table and shared read, plus user-only submission.
- [x] 1.2 Regenerate OpenAPI and Dart via make api-client. Verify with make api-check and sync_report_parity before wiring clients.

## 2. Read in Files

- [ ] 2.1 Start with failing SyncReport.test.ts for missing, reported, stale and denied states on folder details in web and embedded General. Use the same view in both.

## 3. Publish from desktop clients

- [ ] 3.1 Start with failing reports_only_current_check in the desktop integration tracked by #1824. Submit bounded states on completed checks without delaying offline recovery. Keep device proof open under #1824.
- [ ] 3.2 Run focused tests, make check, verify and all applicable PR checks before merge.
