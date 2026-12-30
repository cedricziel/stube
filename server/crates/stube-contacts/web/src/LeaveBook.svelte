<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    clientOf,
    ownerless,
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
    /** One that somebody else shares with this person by name. */
    book: Book;
    done: (outcome: Outcome) => void;
  } = $props();
  const t = texts();
  let busy = $state(false);
  const { name, whose, share, seen_by, can_change } = $derived(book);
</script>

<Confirm
  {ctx}
  request={async (header: Key) => {
    await clientOf(ctx).DELETE("/api/v1/shares/{id}", {
      params: { path: { id: share ?? "" }, header },
      signal: within(ctx),
    });
    return undefined;
  }}
  title={t.leave.title(name)}
  description={seen_by === "household"
    ? t.leave.household(name, can_change)
    : ownerless(book)
      ? t.leave.ownerless(name)
      : t.leave.people(name, whose)}
  action={t.menu.leave}
  danger
  lost={t.leave.lost}
  bind:busy
  {done}
/>
