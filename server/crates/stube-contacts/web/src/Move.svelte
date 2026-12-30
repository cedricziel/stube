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
  import { texts } from "./texts/index.ts";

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
  const t = texts().move;
  const name = $derived(nameOf(to));
  /** What those lose who see it now. */
  const loss = $derived(from && isMine(from) ? "" : t.lose);
  const description = $derived.by(() => {
    if (isMine(to)) return from && isMine(from) ? t.stillYou : t.onlyYou;
    // Everyone who could see it before sees the household's too.
    if (to.kind === "shared") return t.shared;
    return to.seen_by === "people" ? t.people(people(to)) + loss : t.household;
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
  title={t.title(card.contact.name, name)}
  {description}
  action={t.action(name)}
  lost={t.lost}
  told={{
    409: t.conflict(name),
    507: t.full(name),
  }}
  bind:busy
  {done}
/>
