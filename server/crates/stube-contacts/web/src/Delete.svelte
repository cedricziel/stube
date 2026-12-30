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
  title={`Delete “${card.contact.name}”?`}
  description={book && isMine(book)
    ? "This deletes your contact in Stube and on your phones. Only you see it."
    : book?.seen_by === "people"
      ? "This deletes the contact for everyone who sees this address book and on their phones."
      : "This deletes the contact for everyone in the household and on their phones."}
  action="Delete contact"
  danger
  lost={{
    out: "You are signed out, so nothing can be deleted here. Reload the page and sign in again.",
    unknown:
      "The server did not answer, so it is not known whether it was deleted. Try again: it is deleted only once.",
  }}
  bind:busy
  {done}
/>
