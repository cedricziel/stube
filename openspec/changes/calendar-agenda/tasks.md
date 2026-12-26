## 1. Find shared series without knowing an ID

- [x] 1.1 Start with calendar_list_parity. Expose ordered IDs over REST and MCP, test denial and update the module skill and guide. Check generated clients with make api-client (Calendar is outside the default build).

## 2. Open Calendar on web

- [x] 2.1 Start with “shows the moved pickup once” and “clears on denial”. Register the bundled agenda, test the web view and update stube-ui.
- [x] 2.2 Start with “bounds imported titles and visible occurrences” and “keeps embedded offsets independent”. Bound rendered agenda text without rewriting imports and verify resource-local time zones.

## 3. Share a weekly pickup

- [x] 3.1 Start with “retries the same shared series”. Create a timed weekly series with explicit audience, safe retry and denial.

## 4. Move one occurrence

- [x] 4.1 Start with “moves only the selected pickup”. Save a conditional exception, test denial and conflicts and document cross-client verification.

## 5. Finish inside Hub

- [x] 5.1 Start with “calendar opens inside Hub without launching a browser” and “Hub mounts Calendar and drops revoked pickups”. Enable only Calendar with the existing sign-in scopes after the shared session regression clears.
- [ ] 5.2 Run focused checks, make check across areas and verify before PRs. Require independent review and applicable CI.
