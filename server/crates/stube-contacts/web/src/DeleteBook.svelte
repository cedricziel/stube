<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    clientOf,
    count,
    isMine,
    local,
    within,
    type Book,
    type Key,
    type Outcome,
  } from "./api.ts";
  import Confirm from "./Confirm.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    book,
    done,
  }: {
    ctx: ModuleContext;
    book: Book;
    done: (outcome: Outcome) => void;
  } = $props();
  const t = texts().deleteBook;
  let busy = $state(false);
  /** Others have it now. A share does not come back with the address book. */
  const shared = $derived(!isMine(book));
</script>

<Confirm
  {ctx}
  request={async (header: Key) => {
    await clientOf(ctx).DELETE("/api/contacts/v1/books/{id}", {
      params: { path: { id: local(book.id) }, header },
      signal: within(ctx),
    });
    return undefined;
  }}
  title={t.title(book.name)}
  description={t.description(
    book.contacts ? count(book, ctx.session.locale) : undefined,
    shared,
  )}
  action={t.action}
  danger
  lost={t.lost}
  bind:busy
  {done}
/>
