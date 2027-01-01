<script lang="ts" generics="T extends RecentlyDeletedRow">
  import { onMount } from "svelte";
  import { ProblemError } from "@stube/sdk";
  import type {
    RecentlyDeletedOutcome,
    RecentlyDeletedPage,
    RecentlyDeletedRow,
    RecentlyDeletedTexts,
  } from "./recently-deleted.ts";
  import RestoreDialog from "./RestoreDialog.svelte";

  let {
    load,
    restore,
    about,
    asks = () => false,
    texts,
    unreadableType,
    signal,
    done,
  }: {
    /** Reads one page of what can come back. */
    load: (cursor?: string) => Promise<RecentlyDeletedPage<T>>;
    /** Sends one restore with the key that names this attempt. */
    restore: (row: T, key: string) => Promise<unknown>;
    /** What a row holds and until when it can be restored. */
    about: (row: T) => string;
    /** Whether restoring this row replaces its current version and asks first. */
    asks?: (row: T) => boolean;
    texts: RecentlyDeletedTexts;
    /** The problem type that says the kept row cannot be read. */
    unreadableType: string;
    signal: AbortSignal;
    done: (outcome: RecentlyDeletedOutcome) => void;
  } = $props();

  let rows = $state.raw<readonly T[]>();
  let next = $state.raw<string | null>(null);
  let loadingMore = $state(false);
  let moreFailed = $state(false);
  let restoring = $state<string>();
  let failed = $state<string>();
  /** One key for every try to restore a row, so that a lost answer does no harm. */
  const keys: Record<string, string> = {};

  const signedOut = (error: unknown) =>
    error instanceof ProblemError &&
    (error.status === 401 ||
      error.type === "urn:stube:problem:web:csrf-failed");

  async function loadRows() {
    failed = undefined;
    moreFailed = false;
    try {
      const page = await load();
      rows = page.items;
      next = page.next_cursor;
    } catch (error) {
      if (signal.aborted) return;
      if (signedOut(error)) {
        failed = texts.signedOut;
        return;
      }
      if (error instanceof ProblemError && error.status === 403) {
        done({ result: "denied", problem: error });
        return;
      }
      if (error instanceof ProblemError && error.status === 404) {
        done({ result: "gone" });
        return;
      }
      failed = texts.loadFailed;
    }
  }

  async function more() {
    if (!next || loadingMore) return;
    loadingMore = true;
    moreFailed = false;
    try {
      const page = await load(next);
      rows = [...(rows ?? []), ...page.items];
      next = page.next_cursor;
    } catch (error) {
      if (signal.aborted) return;
      if (signedOut(error)) {
        failed = texts.signedOut;
        return;
      }
      if (error instanceof ProblemError && error.status === 403) {
        done({ result: "denied", problem: error });
        return;
      }
      if (error instanceof ProblemError && error.status === 404) {
        done({ result: "gone" });
        return;
      }
      moreFailed = true;
    } finally {
      loadingMore = false;
    }
  }

  async function restoreRow(row: T) {
    restoring = row.id;
    failed = undefined;
    const key = (keys[row.id] ??= JSON.stringify(crypto.randomUUID()));
    try {
      await restore(row, key);
      done({ result: "restored" });
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof ProblemError) {
        if (error.status === 404) {
          rows = rows?.filter((other) => other.id !== row.id);
          failed = texts.tooLate(row.name);
          return;
        }
        if (error.status === 403) {
          done({ result: "denied", problem: error });
          return;
        }
        if (error.status === 507) {
          failed = texts.full;
          return;
        }
        if (error.type === unreadableType) {
          failed = texts.unreadable(row.name);
          return;
        }
      }
      failed = signedOut(error) ? texts.signedOut : texts.unknown;
    } finally {
      restoring = undefined;
    }
  }

  onMount(() => void loadRows());
</script>

<RestoreDialog
  title={texts.title}
  description={texts.description}
  items={rows}
  {about}
  none={texts.none}
  {failed}
  {restoring}
  more={next !== null}
  {loadingMore}
  {moreFailed}
  confirm={(row: T) =>
    asks(row)
      ? {
          title: texts.question(row.name),
          description: texts.replaces,
          action: texts.confirm,
        }
      : undefined}
  onrestore={(row: T) => void restoreRow(row)}
  onmore={() => void more()}
  onretry={() => void loadRows()}
  onclose={() => {
    done({ result: "closed" });
  }}
/>
