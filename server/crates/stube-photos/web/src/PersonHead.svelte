<script lang="ts">
  import { onMount, tick } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, focusedElement, IconButton, MenuButton } from "@stube/ui";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import HidePerson from "./HidePerson.svelte";
  import NamePerson from "./NamePerson.svelte";
  import SamePerson from "./SamePerson.svelte";
  import { isProblem, readPerson, type Person, type Reread } from "./people.ts";
  import { peopleTexts } from "./texts/people-en.ts";

  /** The title line above a person's photos: the way back, who it is, and naming them. */
  let {
    api,
    signal,
    id,
    gone,
    compact,
    onback,
    onmerged,
    onsaid,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** The global id of the person; `null` for an address of nobody. */
    id: string | null;
    /** None of their photos is here, so there is nobody to name either. */
    gone: boolean;
    /** On a phone the buttons move to a further line, and the name stays whole. */
    compact: boolean;
    onback: () => void;
    /** The person got the photos of another one. */
    onmerged: () => void;
    /** Says briefly what happened, where the page looks the same after it. */
    onsaid: (message: string) => void;
  } = $props();

  const texts = peopleTexts();
  let person: Person | null = $state.raw(null);
  let naming = $state(false);
  let merging = $state(false);
  let hiding = $state(false);
  let heading: HTMLElement | undefined = $state();

  /** Counts reads and saves, so that an answer from before the last one changes nothing. */
  let reads = 0;
  const known = $derived.by(() => (gone ? null : person));

  /** Reads the person again. Whoever was read stays, and the photos below say what is wrong. */
  async function read(): Promise<Reread> {
    if (id === null) return "gone";
    const mine = ++reads;
    try {
      const now = await readPerson(api, id, signal);
      if (mine === reads) person = now;
      return "read";
    } catch (error) {
      return isProblem(error, 404) ? "gone" : "failed";
    }
  }

  onMount(() => {
    void read();
    // Not under the form: a save is held against the person as they were when it was opened.
    const stop = keepFresh(
      async () => naming || merging || hiding || (await read()) !== "failed",
      LIST_MS,
    );
    void tick().then(() => {
      const at = focusedElement();
      if (!at || at === document.body) heading?.focus();
    });
    return stop;
  });
</script>

<div class={["head", { compact }]}>
  <IconButton icon="chevron-left" label={texts.back} onclick={onback} />
  <h1 bind:this={heading} tabindex="-1" title={known?.name}>
    {known ? (known.name ?? texts.unnamed) : texts.person}
  </h1>
  {#if known}
    <Button
      variant={known.name ? "secondary" : "primary"}
      onclick={() => {
        // An answer still on its way would bring a revision that the form never showed.
        reads += 1;
        naming = true;
      }}
    >
      {known.name ? texts.rename : texts.addName}
    </Button>
    <MenuButton
      label={texts.more}
      icon="menu"
      items={[
        // The joined person would be as hidden as this one, and nobody would find them in People.
        ...(known.hidden
          ? []
          : [
              {
                id: "same",
                label: texts.same.action,
                onselect: () => {
                  reads += 1;
                  merging = true;
                },
              },
            ]),
        {
          id: "hide",
          label: known.hidden ? texts.show.action : texts.hide.action,
          onselect: () => {
            reads += 1;
            hiding = true;
          },
        },
      ]}
    />
  {/if}
</div>
{#if person}
  <NamePerson
    bind:open={naming}
    {api}
    {signal}
    {person}
    onsaved={(saved: Person) => {
      reads += 1;
      person = saved;
    }}
    onrefresh={read}
  />
  <HidePerson
    bind:open={hiding}
    {api}
    {signal}
    {person}
    ondone={(saved: Person) => {
      reads += 1;
      person = saved;
      onsaid(saved.hidden ? texts.hide.done : texts.show.done);
      if (saved.hidden) onback();
    }}
    onrefresh={read}
  />
  <SamePerson
    bind:open={merging}
    {api}
    {signal}
    {person}
    onmerged={(merged: Person) => {
      reads += 1;
      person = merged;
      onmerged();
    }}
  />
{/if}

<style>
  .head {
    display: flex;
    flex: 1;
    gap: var(--space-2);
    align-items: center;
    min-inline-size: 0;
  }
  .head.compact {
    display: contents;
  }
  h1 {
    min-inline-size: 0;
    margin: 0;
    overflow: hidden;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  h1:focus {
    outline: none;
  }
  h1:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
</style>
