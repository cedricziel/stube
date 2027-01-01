<script lang="ts">
  import { onMount } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { RestoreDialog } from "@stube/ui";
  import {
    clientOf,
    local,
    nameOf,
    newKey,
    signedOut,
    within,
    type Book,
    type Key,
    type RecentOutcome,
    type Schemas,
  } from "./api.ts";
  import { texts } from "./texts/index.ts";

  type Deletion = Schemas["ContactDeletion"];
  const PAGE = 50;

  let {
    ctx,
    book,
    done,
  }: {
    ctx: ModuleContext;
    /** The address book whose deletions are shown. */
    book: Book;
    done: (outcome: RecentOutcome) => void;
  } = $props();

  const t = texts().recent;
  const client = $derived(clientOf(ctx));
  const locale = $derived(ctx.session.locale);
  const zone = $derived(ctx.session.timeZone);
  const day = $derived(
    new Intl.DateTimeFormat(locale, {
      day: "numeric",
      month: "long",
      timeZone: zone,
    }),
  );
  const clock = $derived(
    new Intl.DateTimeFormat(locale, { timeStyle: "short", timeZone: zone }),
  );
  let rows = $state.raw<Deletion[]>();
  let next = $state.raw<string | null>(null);
  let loadingMore = $state(false);
  let moreFailed = $state(false);
  let restoring = $state<string>();
  let failed = $state<string>();
  /** One key for every try to restore a row, so that a lost answer does no harm. */
  const keys: Record<string, Key> = {};

  function about(row: Deletion) {
    const on = day.format(new Date(row.kept_at));
    const until = day.format(new Date(row.restorable_until));
    return row.reason === "replaced"
      ? t.replaced(on, clock.format(new Date(row.kept_at)), until)
      : t.deleted(on, until);
  }

  async function read(cursor?: string) {
    const { data } = await client.GET("/api/contacts/v1/books/{id}/deletions", {
      params: {
        path: { id: local(book.id) },
        query: { limit: PAGE, ...(cursor ? { cursor } : {}) },
      },
      signal: within(ctx),
    });
    return data;
  }

  async function load() {
    failed = undefined;
    moreFailed = false;
    try {
      const data = await read();
      rows = data.items;
      next = data.next_cursor;
    } catch (error) {
      if (ctx.signal.aborted) return;
      if (signedOut(error)) {
        failed = t.signedOut;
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
      failed = t.loadFailed;
    }
  }

  async function more() {
    if (!next || loadingMore) return;
    loadingMore = true;
    moreFailed = false;
    try {
      const data = await read(next);
      rows = [...(rows ?? []), ...data.items];
      next = data.next_cursor;
    } catch (error) {
      if (ctx.signal.aborted) return;
      if (signedOut(error)) {
        failed = t.signedOut;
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

  async function restore({ id, name }: Deletion) {
    restoring = id;
    failed = undefined;
    const header = (keys[id] ??= newKey());
    try {
      await client.POST(
        "/api/contacts/v1/books/{id}/deletions/{deletion}/restore",
        {
          params: { path: { id: local(book.id), deletion: id }, header },
          signal: within(ctx),
        },
      );
      done({ result: "restored" });
    } catch (error) {
      if (ctx.signal.aborted) return;
      if (error instanceof ProblemError) {
        if (error.status === 404) {
          rows = rows?.filter((row) => row.id !== id);
          failed = t.tooLate(name);
          return;
        }
        if (error.status === 403) {
          done({ result: "denied", problem: error });
          return;
        }
        if (error.status === 507) {
          failed = t.full(nameOf(book));
          return;
        }
        if (error.type === "urn:stube:problem:contacts:unreadable") {
          failed = t.unreadable(name);
          return;
        }
      }
      failed = signedOut(error) ? t.signedOut : t.unknown;
    } finally {
      restoring = undefined;
    }
  }

  onMount(() => void load());
</script>

<RestoreDialog
  title={t.title}
  description={t.description(nameOf(book))}
  items={rows}
  {about}
  none={t.none}
  {failed}
  {restoring}
  more={next !== null}
  {loadingMore}
  {moreFailed}
  confirm={(row: Deletion) =>
    row.reason === "replaced"
      ? {
          title: t.question(row.name),
          description: t.replaces,
          action: t.confirm,
        }
      : undefined}
  onrestore={(row: Deletion) => void restore(row)}
  onmore={() => void more()}
  onretry={() => void load()}
  onclose={() => {
    done({ result: "closed" });
  }}
/>
