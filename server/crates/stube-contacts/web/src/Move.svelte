<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import {
    at,
    clientOf,
    isMine,
    people,
    nameOf,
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
    from,
    to,
    busy = $bindable(),
    done,
  }: {
    ctx: ModuleContext;
    card: Card;
    /** The address book that the contact is in. */
    from: Book | undefined;
    /** The address book that the contact goes to. */
    to: Book;
    busy: boolean;
    done: (outcome: Outcome) => void;
  } = $props();
  const name = $derived(nameOf(to));
  /** What those lose who see it now. */
  const loss = $derived(
    from && isMine(from)
      ? ""
      : " Who sees only the old address book will no longer see this contact. Copies on their phones go away at the next refresh.",
  );
  const description = $derived.by(() => {
    if (isMine(to))
      return from && isMine(from)
        ? "Only you see it there, as now."
        : "The others will no longer see this contact. Copies on their phones go away at the next refresh.";
    // Everyone who could see it before sees the household's too.
    if (to.kind === "shared")
      return "Everyone in your household except guests will see and can change this contact.";
    return to.seen_by === "people"
      ? `${people(to)} will see this contact.${loss}`
      : `Everyone in your household except guests will see this contact.`;
  });
</script>

<Confirm
  {ctx}
  request={async (key: Key) => {
    const { data } = await clientOf(ctx).POST(
      "/api/contacts/v1/cards/{name}/move",
      {
        params: { ...at(card), header: once(card, key) },
        body: { to: to.id },
        signal: within(ctx),
      },
    );
    return data;
  }}
  title={`Move “${card.contact.name}” to ${name}?`}
  {description}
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
