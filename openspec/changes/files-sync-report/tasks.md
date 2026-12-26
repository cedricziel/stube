## 1. Check a folder through REST and MCP

- [ ] 1.1 Start with failing sync_report_parity for missing, conflict, stale, denied and replayed reports. Add the Files table and shared read, plus user-only submission.
- [ ] 1.2 Regenerate OpenAPI and Dart via make api-client. Verify with make api-check and sync_report_parity before wiring clients.

## 2. Read in Files

- [ ] 2.1 Start with failing SyncReport.test.ts for missing, reported, stale and denied states on folder details in web and embedded General. Use the same view in both.
- [ ] 2.2 Start with failing reports_only_current_check in desktop. Submit bounded states on completed checks without delaying offline recovery. Keep device proof open under #1824.
- [ ] 2.3 Run focused tests, make check, verify and all applicable PR checks before merge.
