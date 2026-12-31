# Tasks

## 1. Photos app: the ledger off the UI thread (scope `app-photos`)

Failing tests in `clients/apps/photos/test/backup/ledger_isolate_test.dart`.

- [x] 1.1 Run a new and an existing ledger's SQLite on its own isolate: `a_new_ledger_runs_sqlite_off_the_callers_isolate` and `an_existing_ledger_runs_sqlite_off_the_callers_isolate`.
- [x] 1.2 Return from close only once the file is closed, also after a refused open: `a_closed_ledger_holds_no_file_open` and `a_refused_open_holds_no_file_open`.
- [x] 1.3 Release the lock when the opening isolate is killed mid-transaction: `a_killed_opener_leaves_no_lock`.
- [x] 1.4 Leave the account's folder free after a backup is closed mid-run, as sign-out and an account switch do: `closing_a_backup_mid_run_frees_the_accounts_ledger`.
- [x] 1.5 After a server restore, say nothing is backed up only once the status was read again; the reads no longer end within one frame. Failing test `opening it after a restore sends the lost items again` in `clients/apps/photos/test/photos_backup_page_run_test.dart`.
- [x] 1.6 Close a ledger that finishes opening after its page was left, also across an account switch or sign-out: `leaving while the ledger opens, then …, releases it` (three cases) in `clients/apps/photos/test/app_root_backup_test.dart`. Release assertions there read `/proc/self/fd` or `lsof` and wait up to 10 s for the close.
- [x] 1.7 Let links that run at once share one device-folder lookup: with the ledger's replies crossing isolates, the second of a first backup's items could be told `folder-changed` and stop the run. Failing test `two_first_links_at_once_make_one_folder_and_both_succeed` in `clients/apps/photos/test/backup/files_target_test.dart`.
