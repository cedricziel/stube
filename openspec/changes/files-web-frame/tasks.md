# Tasks

## 1. Toolbar, rows, footer and phone (scope `files`)

- [ ] 1.1 The wide toolbar, the rows and the footer; prove with `frame.test.ts`.
- [ ] 1.2 The phone layout at 390 and 320 px, light and dark; prove with `frame.test.ts` and `browser/files-frame.browser.test.ts`.
- [ ] 1.3 The widths between, with Details closed and open; prove with `browser/files-widths.test.ts`.

## 2. Previews and folder item counts (scope `files`)

Requires: files-web-frame group 1

- [ ] 2.1 Amend this change with what previews and counts cost the server and who may learn a count, then build them; prove with the failing tests that amendment names.

## 3. Shares of a page of items (scope `core`)

- [ ] 3.1 `GET /shares?objects=`; prove with the `many_objects_*` tests in `stube-authz`.
- [ ] 3.2 `GET /share-links?objects=`; prove with the `many_objects_*` tests in `links.rs`.

## 4. Who can see what (scope `files`)

Requires: files-web-frame group 1, files-web-frame group 3

- [ ] 4.1 Amend this change with what the list says about access, only to people who may share, then build it; prove with the failing tests that amendment names.
