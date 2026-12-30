## 1. Try the same series in two calendar apps

- [x] 1.1 Start with `test_pickup_in_both_zones` against missing files. Supply synthetic before and after .ics files and a repeatable import drill so members can check both local displays without sharing personal data. Confirm with an independent calendar reader.

## 2. Keep unrelated appointments out of an import

- [x] 2.1 Start with `rejects_mixed_calendar` and `preserves_pickup_bytes`. Build the bounded single-series reader for Calendar so importing a shared event cannot silently include another appointment. Preserve source bytes for export.

## 3. Persist one household's series

- [x] 3.1 Start with `calendar_is_private_to_current_members` and `stale_edit_keeps_newer_bytes`. Register the module (off by default per household), migration and shared service, enforce scoped membership and atomic revisions, test isolation with the same UID and update stube-module.

## 4. Import and export a resource

- [x] 4.1 Start with `calendar_import_export_parity` and `calendar_retry_after_revocation`. Wire REST and MCP to the service, test denial and replay, run make api-client and update affected apps.

## 5. Find the shared calendar on a phone

- [x] 5.1 Start with `calendar_discovery_requires_bound_member`. Add the well-known claim, principal and home discovery, scoped collection properties, protocol exemption and setup instructions.

## 6. Refresh a series on another phone

- [x] 6.1 Start with `calendar_report_hides_revoked_series`. Serve authorized calendar-query, multiget, GET and HEAD with ETags. Check denied reports, foreign hrefs and private controls.

## 7. Move one pickup from a phone

- [x] 7.1 Start with `phone_put_moves_one_occurrence`. Support conditional DAV writes. Test retries, scope denial and a second client's refresh against the portable series.
- [ ] 7.2 Follow the [checklist](https://github.com/cedricziel/stube/issues/1829#issuecomment-8200630367) of the device trial. Run the two-phone drill with separate synthetic accounts, record app versions and results including private control and reimport. Keep #1609 open until demonstrated.
- [ ] 7.3 Run focused local checks, make check across areas and the verify skill. Require applicable CI and independent review on each PR.
