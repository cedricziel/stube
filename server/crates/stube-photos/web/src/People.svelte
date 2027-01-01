<script lang="ts">
  import { onMount, tick, untrack, type Snippet } from "svelte";
  import type { ApiAccess, ProblemError } from "@stube/sdk";
  import {
    Button,
    CoverGrid,
    EmptyState,
    focusedElement,
    MenuButton,
    ProblemView,
    Spinner,
  } from "@stube/ui";
  import { readProblem } from "./albums.ts";
  import { keepFresh, LIST_MS } from "./fresh.ts";
  import MorePhotos from "./MorePhotos.svelte";
  import { faceUrl, listPeople, type Person } from "./people.ts";
  import { peopleTexts } from "./texts/people-en.ts";

  /** The people in the household's photos as round tiles; one opens their photos. */
  let {
    api,
    signal,
    off,
    from,
    hidden = $bindable(false),
    onopen,
    onsaid,
    tabs,
  }: {
    api: ApiAccess;
    signal: AbortSignal;
    /** Whether the household does not let faces be recognised; `null` until that is known. */
    off: boolean | null;
    /** The person whose page was left for this screen; their tile takes the focus. */
    from: string | null;
    /** Whether the people that the household hid are shown too. */
    hidden?: boolean;
    onopen: (id: string) => void;
    /** Says briefly what happened, where the screen looks the same after it. */
    onsaid: (message: string) => void;
    /** On a phone, the tabs that stand where the title would. */
    tabs?: Snippet | undefined;
  } = $props();

  const texts = peopleTexts();
  let section: HTMLElement | undefined = $state();
  let people: readonly Person[] | null = $state.raw(null);
  let nextCursor: string | null = $state(null);
  let problem: ProblemError | null = $state.raw(null);
  /** Nobody is shown because the household hid everybody. */
  let allHidden = $state(false);
  let more: "idle" | "loading" | "error" = $state("idle");
  /** Further pages came: reading the first one again would take them off the screen. */
  let further = false;
  let reads = 0;

  async function read(): Promise<boolean> {
    if (further) return true;
    const mine = ++reads;
    try {
      const page = await listPeople(api, null, signal, hidden);
      const none = page.items.length === 0 && !hidden;
      const everybodyHidden =
        none && (await listPeople(api, null, signal, true)).items.length > 0;
      if (mine !== reads) return true;
      allHidden = everybodyHidden;
      people = page.items;
      nextCursor = page.nextCursor;
      problem = null;
      return true;
    } catch (error) {
      if (signal.aborted || mine !== reads) return true;
      // What is on the screen stays when it cannot be read again.
      if (!people) problem = readProblem(error, texts.failed);
      return false;
    }
  }

  async function readMore(): Promise<void> {
    if (more === "loading" || nextCursor === null) return;
    more = "loading";
    further = true;
    const mine = ++reads;
    try {
      const page = await listPeople(api, nextCursor, signal, hidden);
      if (mine !== reads) return;
      const known = new Set(people?.map((person) => person.id));
      // Someone who moved across the cursor can come twice.
      people = [
        ...(people ?? []),
        ...page.items.filter((person) => !known.has(person.id)),
      ];
      nextCursor = page.nextCursor;
      more = "idle";
    } catch {
      if (!signal.aborted && mine === reads) more = "error";
    }
  }

  /** Whether everybody was read and none of them is hidden. */
  const nobodyHidden = (): boolean =>
    people !== null &&
    nextCursor === null &&
    !people.some((person) => person.hidden);

  /** Shows the hidden people among the others, or leaves them out again. */
  async function toggleHidden(): Promise<void> {
    hidden = !hidden;
    further = false;
    more = "idle";
    people = null;
    nextCursor = null;
    problem = null;
    await read();
    if (hidden && nobodyHidden()) onsaid(texts.nobodyHidden);
  }

  /** The tile of the person who was open, or the title, unless the focus is somewhere on purpose. */
  async function takeFocus(): Promise<void> {
    await tick();
    const at = focusedElement();
    if (at && at !== document.body) return;
    const tile =
      from === null
        ? null
        : section?.querySelector<HTMLElement>(
            `[data-person="${CSS.escape(from)}"]`,
          );
    (
      tile ?? section?.querySelector<HTMLElement>("[data-people-heading]")
    )?.focus();
  }

  onMount(() => keepFresh(read, LIST_MS));
  $effect(() => {
    // Turned on meanwhile, there is something to read.
    if (!off) void untrack(read).then(takeFocus);
  });
</script>

<section
  class="people"
  bind:this={section}
  aria-busy={!off && !people && !problem ? "true" : undefined}
>
  <header class={{ phone: tabs !== undefined }}>
    {@render tabs?.()}
    <h1
      data-people-heading
      class={{ unseen: tabs !== undefined }}
      tabindex="-1"
    >
      {texts.title}
    </h1>
    {#if off === false}
      <span class="menu">
        <MenuButton
          label={texts.more}
          icon="menu"
          items={[
            {
              id: "hidden",
              label: hidden ? texts.leaveOutHidden : texts.showHidden,
              onselect: () => void toggleHidden(),
            },
          ]}
        />
      </span>
    {/if}
  </header>
  <div class="body">
    {#if off}
      <div class="state">
        <EmptyState
          icon="people"
          title={texts.off.title}
          description={texts.off.description}
        />
      </div>
    {:else if problem}
      <div class="state">
        <ProblemView
          {problem}
          onretry={() => {
            void read();
          }}
        />
      </div>
    {:else if people === null || (people.length === 0 && off === null)}
      <div class="state"><Spinner label={texts.loading} /></div>
    {:else if people.length === 0 && allHidden}
      <div class="state">
        <EmptyState icon="people" title={texts.allHidden}>
          {#snippet actions()}
            <Button onclick={() => void toggleHidden()}>
              {texts.showHidden}
            </Button>
          {/snippet}
        </EmptyState>
      </div>
    {:else if people.length === 0}
      <div class="state">
        <EmptyState
          icon="people"
          title={texts.none.title}
          description={texts.none.description}
        />
      </div>
    {:else}
      <CoverGrid
        items={people.map((person) => ({
          key: person.id,
          title: person.name ?? texts.unnamed,
          ...(person.hidden ? { caption: texts.hidden } : {}),
          cover: faceUrl(api, person),
        }))}
        icon="people"
        shape="round"
        keyAttribute="data-person"
        {onopen}
      />
      {#if nextCursor !== null}
        <MorePhotos
          now={more}
          problem={texts.moreFailed}
          says
          after={nextCursor}
          onmore={readMore}
        />
      {/if}
    {/if}
  </div>
</section>

<style>
  .people {
    display: flex;
    flex: 1;
    flex-direction: column;
    min-block-size: 0;
  }
  header {
    box-sizing: border-box;
    display: flex;
    flex: none;
    align-items: center;
    min-block-size: calc(var(--space-12) + var(--space-2));
    padding: var(--space-2) var(--space-6);
    border-block-end: 1px solid var(--line);
  }
  header.phone {
    min-block-size: 0;
    padding: var(--space-1) var(--space-3);
  }
  h1 {
    margin: 0;
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  h1:focus {
    outline: none;
  }
  h1:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
  .menu {
    margin-inline-start: auto;
  }
  .unseen {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .body {
    display: flex;
    flex: 1;
    flex-direction: column;
    gap: var(--space-4);
    min-block-size: 0;
    padding: var(--space-4) var(--space-6);
    overflow-y: auto;
  }
  .phone + .body {
    padding-inline: var(--space-3);
  }
  .state {
    display: grid;
    flex: 1;
    place-items: center;
  }
</style>
