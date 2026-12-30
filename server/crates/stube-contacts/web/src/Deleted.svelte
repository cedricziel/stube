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
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    done,
  }: {
    ctx: ModuleContext;
    /** `problem` ended the access to all address books. */
    done: (restored?: Book, problem?: ProblemError) => void;
  } = $props();
  const t = texts().deleted;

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
    if (signedOut(error)) failed = t.signedOut;
    else if (error instanceof ProblemError && error.status === 403)
      done(undefined, error);
    else failed = words;
  }

  async function load() {
    failed = undefined;
    try {
      places = await books(ctx, true);
    } catch (error) {
      refused(error, t.loadFailed);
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
        failed ??= t.tooLate(name);
      } else refused(error, t.unknown);
    } finally {
      restoring = undefined;
    }
  }

  onMount(() => void load());
</script>

<RestoreDialog
  title={t.title}
  description={t.description}
  items={places}
  about={(book: Book) =>
    count(book, locale) +
    (book.restorable_until
      ? t.until(day.format(new Date(book.restorable_until)))
      : "")}
  none={t.none}
  {failed}
  {restoring}
  onrestore={(book: Book) => void restore(book)}
  onretry={() => void load()}
  onclose={() => {
    done();
  }}
/>
