<script lang="ts">
  import { onMount } from "svelte";
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import { RestoreDialog } from "@stube/ui";
  import {
    books,
    clientOf,
    count,
    local,
    newKey,
    signedOut,
    within,
    type Book,
    type Key,
  } from "./api.ts";

  let {
    ctx,
    done,
  }: {
    ctx: ModuleContext;
    /** `problem` ended the access to all address books. */
    done: (restored?: Book, problem?: ProblemError) => void;
  } = $props();

  let places = $state.raw<Book[]>();
  let restoring = $state<string>();
  let failed = $state<string>();
  /** One key for every try to restore a book, so that a lost answer does no harm. */
  const keys: Record<string, Key> = {};
  const locale = $derived(ctx.session.locale);
  const day = $derived(new Intl.DateTimeFormat(locale, { dateStyle: "long" }));

  /** What a person can do about a failure that did not end their access. */
  function refused(error: unknown, words: string) {
    if (ctx.signal.aborted) return;
    if (signedOut(error))
      failed = "You are signed out. Reload the page and sign in again.";
    else if (error instanceof ProblemError && error.status === 403)
      done(undefined, error);
    else failed = words;
  }

  async function load() {
    failed = undefined;
    try {
      places = await books(ctx, true);
    } catch (error) {
      refused(error, "Could not load the deleted address books.");
    }
  }

  async function restore({ id, name }: Book) {
    restoring = id;
    failed = undefined;
    const header = (keys[id] ??= newKey());
    try {
      const { data } = await clientOf(ctx).POST(
        "/api/contacts/v1/books/{id}/restore",
        {
          params: { path: { id: local(id) }, header },
          signal: within(ctx),
        },
      );
      done(data);
    } catch (error) {
      if (error instanceof ProblemError && error.status === 404) {
        await load();
        failed ??= `“${name}” cannot be restored any more.`;
      } else
        refused(
          error,
          "The server did not answer, so it is not known whether it was restored. Try again: it is restored only once.",
        );
    } finally {
      restoring = undefined;
    }
  }

  onMount(() => void load());
</script>

<RestoreDialog
  title="Deleted address books"
  description="You can restore an address book for 30 days, with all its contacts. Only you see it."
  items={places}
  about={(book: Book) =>
    count(book, locale) +
    (book.restorable_until
      ? `, until ${day.format(new Date(book.restorable_until))}`
      : "")}
  none="You have no deleted address books."
  {failed}
  {restoring}
  onrestore={(book: Book) => void restore(book)}
  onretry={() => void load()}
  onclose={() => {
    done();
  }}
/>
