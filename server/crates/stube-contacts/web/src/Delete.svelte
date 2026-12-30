<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    at,
    clientOf,
    isMine,
    once,
    within,
    type Book,
    type Card,
    type Key,
    type Outcome,
  } from "./api.ts";
  import Confirm from "./Confirm.svelte";
  import { texts } from "./texts/index.ts";

  let {
    ctx,
    card,
    book,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    card: Card;
    /** The address book that it is in. */
    book: Book | undefined;
    busy: boolean;
    done: (outcome: Outcome) => void;
  } = $props();
  const t = texts().deleteContact;
</script>

<Confirm
  {ctx}
  request={async (key: Key) => {
    await clientOf(ctx).DELETE("/api/contacts/v1/cards/{name}", {
      params: { ...at(card), header: once(card, key) },
      signal: within(ctx),
    });
    return undefined;
  }}
  title={t.title(card.contact.name)}
  description={book && isMine(book)
    ? t.you
    : book?.seen_by === "people"
      ? t.people
      : t.household}
  action={t.action}
  danger
  lost={t.lost}
  bind:busy
  {done}
/>
