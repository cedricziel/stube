# Tasks

One group, one PR, commit scope `files`. Each task names the failing test that proves it, written first.

## 1. Helper files are not results

- [x] 1.1 `._*` and `.DS_Store` are recognised and nothing else is; prove with `search::tests::mac_helper_names_are_exactly_these`.
- [x] 1.2 A new or renamed helper file gets no search document, other dotfiles do, and a file renamed from a helper name to a normal one is found; prove with `http::tests::mac_helper_files_are_not_search_results`.
- [x] 1.3 A reindex pages no helper file; prove with `http::tests::a_reindex_drops_indexed_helper_files`.

## 2. Documents already indexed

- [x] 2.1 The cleanup job removes their documents once and marks the files; prove with `http::tests::indexed_helper_files_are_removed_by_the_cleanup`.
