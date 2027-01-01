<script lang="ts">
  import { ProblemError, type ModuleContext } from "@stube/sdk";
  import {
    Button,
    IconButton,
    ProblemView,
    Spinner,
    type MenuItem,
  } from "@stube/ui";
  import { onMount, untrack, type Snippet } from "svelte";
  import {
    audience,
    denied,
    nameOf,
    photoOf,
    problemOf,
    read,
    type Book,
    type Card,
    type Ref,
  } from "./api.ts";
  import Avatar from "./Avatar.svelte";
  import { texts } from "./texts/index.ts";
  import {
    addressLines,
    callOf,
    dayInWords,
    kindWord,
    labelWord,
    mailOf,
  } from "./words.ts";

  let {
    ctx,
    shown,
    places,
    version,
    returned,
    back,
    refused,
    actions,
    move,
    opened,
  }: {
    ctx: ModuleContext;
    shown: Ref;
    /** The address books of this person. */
    places: Book[];
    /** Changes when the contact has to be read again. */
    version: number;
    /** The person comes from its form, so it takes the focus. */
    returned: boolean;
    back: () => void;
    /** The contact is gone, or the person may not see it. */
    refused: (problem: ProblemError) => void;
    actions?: Snippet<[Card]>;
    /** Moves the contact to another book, where there is one. */
    move: (card: Card) => MenuItem | undefined;
    /** The contact is here. A link by its ID did not say its book and its name. */
    opened?: (card: Card) => void;
  } = $props();
  const t = texts().contact;
  let card = $state.raw<Card>();
  let problem = $state.raw<ProblemError>();
  let heading = $state<HTMLElement>();
  let place = $state<HTMLElement>();
  let generation = 0;
  const locale = $derived(ctx.session.locale);
  const contact = $derived(card?.contact);
  const work = $derived(
    [contact?.job_title, contact?.company].filter(Boolean).join(" · "),
  );

  const book = $derived(places.find(({ id }) => id === card?.book));
  const about = $derived(
    contact !== undefined &&
      [contact.birthday, contact.notes, contact.unreadable[0]].some(Boolean),
  );
  const empty = $derived(
    contact !== undefined &&
      !about &&
      [contact.phones, contact.emails, contact.addresses, contact.extras].every(
        (list) => list.length === 0,
      ),
  );

  async function load() {
    const current = ++generation;
    problem = undefined;
    try {
      const found = await read(ctx, shown);
      if (current !== generation) return;
      card = found;
      opened?.(found);
    } catch (error) {
      if (current !== generation || ctx.signal.aborted) return;
      card = undefined;
      const status = error instanceof ProblemError ? error.status : 0;
      if (denied(error) || status === 404) refused(error as ProblemError);
      else problem = problemOf(error, t.loadFailed);
    }
  }
  let seen: number | undefined;
  $effect(() => {
    if (version === seen) return;
    seen = version;
    untrack(() => void load());
  });
  onMount(() => {
    // On a phone this view replaces the list. Beside it, the list keeps the focus.
    if (returned || !place?.closest("[data-beside]")) heading?.focus();
    return () => {
      generation++;
      card = undefined;
    };
  });
</script>

<article bind:this={place} aria-labelledby="contact-name">
  <div class="bar">
    <span class="back">
      <IconButton icon="chevron-left" label={t.back} onclick={back} />
    </span>
    {#if card}{@render actions?.(card)}{/if}
  </div>
  <header>
    {#if card}
      {const { has_photo, name } = $derived(card.contact)}
      <Avatar {name} photo={photoOf(ctx, { ...card, has_photo })} large />
    {/if}
    <h2 id="contact-name" bind:this={heading} tabindex="-1">
      <bdi>{contact?.name ?? t.unnamed}</bdi>
    </h2>
    {#if work}<p class="work"><bdi>{work}</bdi></p>{/if}
  </header>
  {#if card && book}
    {const action = $derived(move(card))}
    <div class="seen">
      <p><b>{nameOf(book)}.</b> {audience(book)}</p>
      {#if action}
        <Button onclick={action.onselect}>{action.label}</Button>
      {/if}
    </div>
  {/if}
  {#if problem}
    <ProblemView {problem} onretry={() => void load()} />
  {:else if !contact}
    <Spinner label={t.loading} />
  {:else}
    {#snippet entry(label: string, value: string, link?: string)}
      <div>
        <dt>{label}</dt>
        <dd>
          {#if link}
            <!-- A page opens beside the app. A call or a message leaves it in place. -->
            {const page = $derived(/^http/i.test(link))}
            <a
              href={link}
              target={page ? "_blank" : undefined}
              rel={page ? "noopener noreferrer" : undefined}
            >
              <bdi>{value}</bdi>
            </a>
          {:else}<bdi>
              {value}
            </bdi>{/if}
        </dd>
      </div>
    {/snippet}
    {const kept = $derived(t.otherApp)}
    <div class="groups">
      {#if contact.phones.length}
        <section aria-label={t.phones}>
          <h3>{t.phone}</h3>
          <dl>
            {#each contact.phones as { id, value, label, readable } (id)}
              {@render entry(
                labelWord(label, t.phone),
                readable ? value : kept,
                readable ? callOf(value) : undefined,
              )}
            {/each}
          </dl>
        </section>
      {/if}
      {#if contact.emails.length}
        <section aria-label={t.emails}>
          <h3>{t.email}</h3>
          <dl>
            {#each contact.emails as { id, value, label, readable } (id)}
              {@render entry(
                labelWord(label, t.email),
                readable ? value : kept,
                readable ? mailOf(value) : undefined,
              )}
            {/each}
          </dl>
        </section>
      {/if}
      {#if contact.addresses.length}
        <section aria-label={t.addresses}>
          <h3>{t.address}</h3>
          <dl>
            {#each contact.addresses as address (address.id)}
              {@render entry(
                labelWord(address.label, t.address),
                address.readable
                  ? addressLines(address, locale).join("\n")
                  : kept,
              )}
            {/each}
          </dl>
        </section>
      {/if}
      {#if about}
        <section aria-label={t.about}>
          <h3>{t.about}</h3>
          <dl>
            {#if contact.birthday}
              {@render entry(
                kindWord("birthday"),
                dayInWords(contact.birthday, locale),
              )}
            {/if}
            {#if contact.notes}{@render entry(
                kindWord("notes"),
                contact.notes,
              )}{/if}
            {#each contact.unreadable as field (field)}
              {@render entry(kindWord(field), kept)}
            {/each}
          </dl>
        </section>
      {/if}
      {#if contact.extras.length}
        <section aria-label={t.more}>
          <h3>{t.more}</h3>
          <dl>
            {#each contact.extras as { kind, label, value }, at (at)}
              {@render entry(
                labelWord(label, kindWord(kind)),
                value,
                /^https?:\/\/\S+$/i.test(value) ? value : undefined,
              )}
            {/each}
          </dl>
        </section>
      {/if}
      {#if empty}
        <p class="work">{t.empty}</p>
      {/if}
    </div>
  {/if}
</article>

<style>
  article {
    display: grid;
    gap: var(--space-4);
    max-inline-size: 40rem;
    margin-inline: auto;
  }
  .bar {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: var(--space-2);
  }
  .back {
    margin-inline-end: auto;
  }
  :global([data-beside]) .back {
    display: none;
  }
  header {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    text-align: center;
  }
  h2,
  h3,
  p,
  dl,
  dd {
    margin: 0;
  }
  h2 {
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
    overflow-wrap: anywhere;
  }
  h2:focus {
    outline: none;
  }
  h3 {
    margin-block-end: var(--space-2);
    font: var(--type-label);
    color: var(--ink-muted);
  }
  .work {
    color: var(--ink-muted);
    overflow-wrap: anywhere;
  }
  .seen {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: center;
    gap: var(--space-2) var(--space-3);
    color: var(--ink-muted);
    font: var(--type-meta);
    text-align: center;
  }
  .groups {
    display: grid;
    gap: var(--space-4);
  }
  dl {
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
  }
  dl > div {
    position: relative;
    display: grid;
    gap: var(--space-1);
    padding: var(--space-3) var(--space-4);
  }
  dl > div + div {
    border-block-start: 1px solid var(--line);
  }
  dt {
    color: var(--ink-muted);
    font: var(--type-meta);
    overflow-wrap: anywhere;
  }
  dd {
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  a {
    color: var(--accent-ink);
  }
  /* The whole row calls or writes, not only the digits. */
  a::after {
    position: absolute;
    inset: 0;
    content: "";
  }
  a:focus-visible {
    outline: none;
    border-radius: var(--radius-xs);
    box-shadow: var(--focus-ring);
  }
</style>
