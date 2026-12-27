## 1. Shop in Hub

- [x] 1.1 `native household tasks`, `in-flight add preserves key`, `stale purchase reloads the household list` and `denied retry clears tasks` cover Hub sign-in scope selection, purchase, retry and revocation. Update guidance and run Flutter checks and verify before PR.

## 2. Assign and complete chores beside purchases

- [x] 2.1 Extend `native household tasks`, `denied retry clears tasks`, `roster denial clears draft` and `returning assignee ends takeover retry` with the eligible picker, next date and revoked roster. Update guidance, run focused Flutter checks and verify, and require green CI.

## 3. Keep the list in view and pick dates

- [x] 3.1 `rows and scroll stay during a change and a refresh`, `failed refresh keeps rows marked stale`, `denial removes stale rows`, `another list never shows the previous rows`, `household switch drops stale rows` and `first due date picker: locale, keyboard, large text` in `tasks_tab_test.dart`. Update guidance, run focused Flutter, visual and spec checks.
