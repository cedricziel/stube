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

  let {
    ctx,
    book,
    done,
  }: {
    ctx: ModuleContext;
    book: Book;
    done: (outcome: Outcome) => void;
  } = $props();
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
  title={`Delete “${book.name}”?`}
  description={(book.contacts
    ? `This deletes the address book with its ${count(book, ctx.session.locale)}, also on your phones.`
    : "This deletes the address book. It has no contacts.") +
    (shared ? " The others no longer see it." : "") +
    " You can restore it for 30 days under More actions, Deleted address books." +
    (shared ? " Then only you see it." : "")}
  action="Delete address book"
  danger
  lost={{
    out: "You are signed out, so nothing can be deleted here. Reload the page and sign in again.",
    unknown:
      "The server did not answer, so it is not known whether it was deleted. Try again: it is deleted only once.",
  }}
  bind:busy
  {done}
/>
