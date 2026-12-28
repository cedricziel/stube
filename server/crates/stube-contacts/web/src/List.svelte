<script lang="ts">
  import { ListView } from "@stube/ui";
  import type { Row } from "./api.ts";
  import Avatar from "./Avatar.svelte";
  import { letterOf } from "./words.ts";

  const ROW = 60;
  let {
    rows,
    selected,
    letters,
    photo,
    open,
    more,
  }: {
    rows: Row[];
    selected: string | undefined;
    /** Shows where each letter starts. */
    letters: boolean;
    photo: (row: Row) => string | undefined;
    /** `moved` when an arrow key led there and the person may go on. */
    open: (href: string, moved: boolean) => void;
    /** The end of what is loaded comes into view. */
    more: () => void;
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
  $effect(() => {
    if (height && scrollTop + 3 * height > rows.length * ROW) more();
  });
</script>

<div
  class="list"
  bind:clientHeight={height}
  role="presentation"
  onkeydowncapture={() => (keyed = true)}
  onpointerdowncapture={() => (keyed = false)}
>
  <ListView
    label="Contacts"
    {items}
    rowHeight={ROW}
    bind:scrollTop
    key={(row: Shown) => row.href}
    textOf={(row: Shown) => row.name}
    selected={selected === undefined ? [] : [selected]}
    onselectionchange={([href]: readonly string[]) => {
      if (href !== undefined) open(href, keyed);
    }}
    onactivate={(row: Shown) => {
      open(row.href, false);
    }}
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
    {/snippet}
  </ListView>
</div>

<style>
  .list {
    flex: 1;
    min-block-size: 0;
  }
  .letter {
    flex: none;
    inline-size: var(--space-5);
    color: var(--ink-muted);
    font: var(--type-label);
  }
  .text {
    display: grid;
    min-inline-size: 0;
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
