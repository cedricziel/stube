# Tasks

## 1. Toolbar, rows, footer and phone (scope `files`)

- [ ] 1.1 The wide toolbar, the rows and the footer; prove with `frame.test.ts`.
- [ ] 1.2 The phone layout at 390 and 320 px, light and dark; prove with `frame.test.ts` and `browser/files-frame.browser.test.ts`.
- [ ] 1.3 The widths between, with Details closed and open; prove with `browser/files-widths.test.ts`.

## 2. Folder item counts (scope `files`)

- [ ] 2.1 `child_count` in the folder listing; prove with `tests/folders.rs` and `tests/sharing.rs`.
- [ ] 2.2 The number in the rows; prove with `web/test/folder-counts.test.ts`.

## 3. The Shared column (scope `files`)

Requires: files-web-frame group 1

- [ ] 3.1 Amend this change with the rule for who may see who can see an item, then build the column; prove with the failing tests that amendment names.
