## 1. Shop in Hub

- [x] 1.1 `native household tasks`, `in-flight add preserves key`, `stale purchase reloads the household list` and `denied retry clears tasks` cover Hub sign-in scope selection, purchase, retry and revocation. Update guidance and run Flutter checks and verify before PR.

## 2. Assign and complete chores beside purchases

- [x] 2.1 Extend `native household tasks`, `denied retry clears tasks`, `roster denial clears draft` and `returning assignee ends takeover retry` with the eligible picker, next date and revoked roster. Update guidance, run focused Flutter checks and verify, and require green CI.

## 3. Keep the list in view and pick dates

- [x] 3.1 `rows and scroll stay during a change and a refresh`, `failed refresh keeps rows marked stale`, `denial removes stale rows`, `another list never shows the previous rows`, `household switch drops stale rows` and `first due date picker: locale, keyboard, large text` in `tasks_tab_test.dart`. Update guidance, run focused Flutter, visual and spec checks.

## 4. Keep Tasks under a refused sign-in

- [x] 4.1 A refused sign-in that has not ended keeps Tasks, and a waiting change survives signing in again. Failing tests `keeps the lists, the open form and what was typed`, `sends a waiting change once after signing in again` and `sends no waiting change under another account` in `clients/apps/general/test/tasks_tab_test.dart`.
- [x] 4.2 Typed input and its open form survive signing in again, also with no waiting change. Failing tests `keeps a typed task across signing in again`, `keeps an open task edit across signing in again` and `keeps a typed list name across signing in again` in `clients/apps/general/test/tasks_tab_test.dart`.
