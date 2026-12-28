<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { path, type Card, type Outcome } from "./api.ts";
  import Confirm from "./Confirm.svelte";

  let {
    ctx,
    card,
    own,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    card: Card;
    /** It is in the person's private book. */
    own: boolean;
    busy: boolean;
    done: (outcome: Outcome) => void;
  } = $props();
</script>

<Confirm
  {ctx}
  {card}
  path={path(card)}
  method="DELETE"
  title={`Delete “${card.contact.name}”?`}
  description={own
    ? "This deletes your private contact in Stube and on your phones."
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
