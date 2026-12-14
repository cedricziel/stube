# Implementation playbook (MVP build workers)

You implement OpenSpec task groups, one PR per group. The orchestrator assigns you a change (and optionally a starting group); you work through that change's groups in order until you are blocked or the change is done.

## Per group

1. **Ready?** In `origin/main`, read `openspec/changes/<change>/tasks.md`. Your group is ready when every group named in its `Requires:` lines has all tasks ticked (`- [x]`) on `origin/main`, and the previous group of your change is ticked. If not ready, stop and report which group blocks you.
2. **Branch** `impl/<change>/g<NN>-<short-slug>` in your own worktree from `origin/main`.
3. **Read** the group's tasks, the spec requirements they implement, and the design sections they cite. Load the matching skill: `stube-module`, `stube-core-extension` or `stube-ui`.
4. **TDD per task:** write the named failing test, run it and see it fail for the stated reason, implement, see it pass, refactor. One semantic commit per task (`feat(core): …`, scopes from `openspec/config.yaml`). Tick the task (`- [x]`) in `tasks.md` in the same commit.
5. **Checks:** `make check` must pass. For Rust dependency changes, follow [Cargo dependency ownership](cargo-dependencies.md). Build into the worktree's own `target/` (do not set `CARGO_TARGET_DIR`; settling the thread cleans it) with `CARGO_INCREMENTAL=0`; check `df -h` before building and stop below 8 GB free. Database tests read `STUBE_TEST_DATABASE_URL` (on the cloud host run `~/opt/bin/pg-stube-ensure` first; see `~/opt/README-stube-test-env.md`); each test run creates and drops its own database. Run a simplification pass on your diff before the last commit (use the `simplify` skill when your harness has one, otherwise do the pass manually).
6. **Spec mismatch:** if the spec is wrong or cannot be implemented as written, make the smallest amendment to that change's spec/design/tasks in the same PR and list it under "Spec amendments" in the PR body. Never diverge silently.
7. **PR:** `gh pr create` to `main`, title = the group's main commit style (`feat(core): add global ids`), body sections Problem / Approach / Tests / Security Impact / Risk (+ "Spec amendments" when any). Keep it under ~500 changed lines; split the group across two PRs if needed.
8. **Review:** CodeRabbit is capped, so every PR gets an independent review before merge: run a high-rigor review of the PR diff (use the `code-review` skill when your harness has one, otherwise review the diff directly), fix what it confirms, and paste its verdict into the PR as a comment. The Cursor security review still runs on GitHub; treat its findings like any other thread.
   Keep user-facing guidance current when workflows change. Refresh only screenshots that help identify a task or state; verify them against shipped UI using synthetic data, label real-widget renders, and place the reproducible capture command beside the guide. Prefer Flutter host tests and headless web, reserving devices or simulators for OS-owned UI. Internal changes and screens where images add little need no capture.
9. **Land it:** watch the PR with the T3 pull-request tools. Fix CI failures. Read every review thread (CodeRabbit, Cursor security review, humans): fix valid findings, reply with a reason to invalid ones, resolve threads. When CI is green and no thread is unresolved, squash-merge (`gh pr merge --squash --delete-branch`). The orchestrator holds the user's authorization to merge on green; that authorization covers your PRs under exactly these conditions. Never merge with a red check or an open finding, never force-push someone else's branch.
10. **Next:** move to the next group. When the change's last group lands, run `openspec archive <change> --yes` on a final branch and land it the same way.

## Coordination

- Shared files (root `Cargo.toml`, `Cargo.lock`, `Makefile`, CI workflows, generated OpenAPI and Dart client) conflict often: rebase onto `origin/main` right before pushing and regenerate generated files instead of hand-merging them.
- Another worker owns every other change. If you need something from a change that is not ticked yet, stop and report; do not implement it yourself.
- Report after each merged PR in one line (PR URL, group, notable amendments), and in under 200 words when you stop.
