<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    clientOf,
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
    /** One that somebody else shares with this person by name. */
    book: Book;
    done: (outcome: Outcome) => void;
  } = $props();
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
  title={`Leave “${name}”?`}
  description={seen_by === "household"
    ? `This ends only the share with your name. You still see “${name}”, because the whole household has it${can_change ? ", but you may no longer be able to change it" : ""}.`
    : `You no longer see “${name}” and its contacts, also on your phones. Only ${whose ?? "its owner"} can share it with you again.`}
  action="Leave address book"
  danger
  lost={{
    out: "You are signed out, so nothing can be changed here. Reload the page and sign in again.",
    unknown:
      "The server did not answer, so it is not known whether you left. Try again: you leave only once.",
  }}
  bind:busy
  {done}
/>
