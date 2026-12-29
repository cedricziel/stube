# Tasks

## 1. Toolbar, rows, footer and phone (scope `files`)

- [ ] 1.1 The wide toolbar, the rows and the footer; prove with `frame.test.ts`.
- [ ] 1.2 The phone layout at 390 and 320 px, light and dark; prove with `frame.test.ts` and `browser/files-frame.browser.test.ts`.
- [ ] 1.3 The widths between, with Details closed and open; prove with `browser/files-widths.test.ts`.

## 2. Folder item counts (scope `files`)

- [ ] 2.1 `child_count` in the folder listing; prove with `tests/folders.rs` and `tests/sharing.rs`.
- [ ] 2.2 The number in the rows; prove with `web/test/folder-counts.test.ts`.

## 3. Shares of a page of items (scope `core`)

- [ ] 3.1 `GET /shares?objects=`; prove with the `many_objects_*` tests in `stube-authz`.
- [ ] 3.2 `GET /share-links?objects=`; prove with the `many_objects_*` tests in `links.rs`.

## 4. Who can see what (scope `files`)

Requires: files-web-frame group 1, files-web-frame group 3

- [x] 4.1 The Shared column, the line below the list and their refresh after changes in Details; prove with `shared-column.test.ts` and `tests/browser/rows-stay.test.ts`.

## 5. Who a shared space is for (scope `files`)

Requires: files-web-frame group 4

- [x] 5.1 `audience` in the space listing and the line worded by it; no row requests without a column; prove with `tests/spaces.rs` and `shared-column.test.ts`.
