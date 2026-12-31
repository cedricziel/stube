<script lang="ts">
  import { Icon, ListView, type Point } from "@stube/ui";
  import type { Ref, Row } from "./api.ts";
  import Avatar from "./Avatar.svelte";
  import { texts } from "./texts/index.ts";
  import { letterOf } from "./words.ts";

  const ROW = 60;
  /** What two lines of text need. More than a row has when the text is large. */
  let lines = $state(0);
  const rowHeight = $derived(Math.max(ROW, lines + 16));
  let {
    rows,
    mark,
    alone,
    selected,
    letters,
    photo,
    open,
    more,
    menu,
  }: {
    rows: Row[];
    /** What to call the book of a contact that is not in the household's. */
    mark: (contact: Row) => string | undefined;
    /** Whether only this person sees a contact. */
    alone: (contact: Row) => boolean;
    selected: Ref | undefined;
    /** Shows where each letter starts. */
    letters: boolean;
    photo: (row: Row) => string | undefined;
    /** `moved` when an arrow key led there and the person may go on. */
    open: (contact: Ref, moved: boolean) => void;
    /** The end of what is loaded comes into view. */
    more: () => void;
    /** Opens the actions of this contact there. */
    menu: (contact: Row, at: Point) => boolean;
  } = $props();
  let scrollTop = $state(0);
  let height = $state(0);
  let keyed = false;

  interface Shown extends Row {
    /** The letter that starts here. */
    letter: string;
  }
  const items = $derived<Shown[]>(
    rows.map((row, at) => {
      const letter = letterOf(row.sort_name);
      const starts =
        letter !== letterOf(rows[at - 1]?.sort_name ?? "\0") || at === 0;
      return { ...row, letter: letters && starts ? letter : "" };
    }),
  );
  // Two books can hold the same name.
  const key = ({ book, href }: Ref) => `${book ?? ""} ${href}`;
  $effect(() => {
    if (height && scrollTop + 3 * height > rows.length * rowHeight) more();
  });
</script>

<div
  class="list"
  bind:clientHeight={height}
  role="presentation"
  onkeydowncapture={() => (keyed = true)}
  onpointerdowncapture={() => (keyed = false)}
>
  <span class="lines text" bind:clientHeight={lines} aria-hidden="true">
    <span>&nbsp;</span><span class="about">&nbsp;</span>
  </span>
  <ListView
    label={texts().contacts}
    {items}
    {rowHeight}
    bind:scrollTop
    {key}
    textOf={(row: Shown) => row.name}
    selected={selected === undefined ? [] : [key(selected)]}
    onselectionchange={([chosen]: readonly string[]) => {
      const row = rows.find((row) => key(row) === chosen);
      if (row) open(row, keyed);
    }}
    onactivate={(row: Shown) => {
      open(row, false);
    }}
    onmenu={menu}
  >
    {#snippet row(contact: Shown)}
      {#if letters}
        <span class="letter" aria-hidden="true">{contact.letter}</span>
      {/if}
      <Avatar name={contact.name} photo={photo(contact)} />
      <span class="text">
        <bdi class="name">{contact.name}</bdi>
        <bdi class="about">
          {contact.company && contact.company !== contact.name
            ? contact.company
            : (contact.phone ?? contact.emails[0] ?? "")}
        </bdi>
      </span>
      {@const book = mark(contact)}
      {#if book}
        <span class="own">
          {#if alone(contact)}<Icon name="lock" size="sm" />{/if}
          <bdi>{book}</bdi>
        </span>
      {/if}
    {/snippet}
  </ListView>
</div>

<style>
  .list {
    position: relative;
    flex: 1 0 12rem;
    min-block-size: 0;
  }
  .lines {
    position: absolute;
    visibility: hidden;
  }
  .letter {
    flex: none;
    inline-size: var(--space-5);
    color: var(--ink-muted);
    font: var(--type-label);
  }
  .own {
    display: inline-flex;
    flex: 0 1 auto;
    align-items: center;
    gap: var(--space-1);
    max-inline-size: 40%;
    min-inline-size: 0;
    margin-inline-start: var(--space-2);
    color: var(--ink-muted);
    font: var(--type-meta);
  }
  .text {
    display: grid;
    flex: 1;
    /* A phone number stays whole beside the long name of an address book. */
    min-inline-size: 7rem;
    margin-inline-start: var(--space-3);
  }
  bdi {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .about {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
