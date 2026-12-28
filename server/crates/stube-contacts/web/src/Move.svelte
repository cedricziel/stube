<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { names, path, type Book, type Card, type Outcome } from "./api.ts";
  import Confirm from "./Confirm.svelte";

  let {
    ctx,
    card,
    to,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    card: Card;
    /** The address book that the contact goes to. */
    to: Book;
    busy: boolean;
    done: (outcome: Outcome) => void;
  } = $props();
  const name = $derived(names[to.kind]);
</script>

<Confirm
  {ctx}
  {card}
  path={path(card, "/move")}
  method="POST"
  body={{ to: to.id }}
  title={`Move “${card.contact.name}” to ${name}?`}
  description={to.kind === "shared"
    ? "Everyone in your household except guests will see and can change this contact."
    : "The others will no longer see this contact. Copies on their phones go away at the next refresh."}
  action={`Move to ${name}`}
  lost={{
    out: "You are signed out, so nothing can be moved here. Reload the page and sign in again.",
    unknown:
      "The server did not answer, so it is not known whether it was moved. Try again: it is moved only once.",
  }}
  told={{
    409: `${name} already has this contact, or an earlier try still runs. Look there before you try again.`,
    507: `${name} is full. Delete a contact there before you move this one.`,
  }}
  bind:busy
  {done}
/>
