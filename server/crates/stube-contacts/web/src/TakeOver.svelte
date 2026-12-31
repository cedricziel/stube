<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    clientOf,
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
    /** One that has no owner. */
    book: Book;
    done: (outcome: Outcome) => void;
  } = $props();
  const t = texts();
  let busy = $state(false);
</script>

<Confirm
  {ctx}
  request={async (header: Key) => {
    await clientOf(ctx).POST("/api/contacts/v1/books/{id}/take-over", {
      params: { path: { id: local(book.id) }, header },
      signal: within(ctx),
    });
    return undefined;
  }}
  title={t.takeOver.title(book.name)}
  description={t.takeOver.description(book.can_change)}
  action={t.menu.takeOver}
  lost={t.takeOver.lost}
  told={{ 409: t.takeOver.hasOwner, 507: t.takeOver.full }}
  bind:busy
  {done}
/>
