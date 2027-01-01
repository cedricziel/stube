<script lang="ts">
  import { tick, untrack } from "svelte";
  import type { ApiAccess } from "@stube/sdk";
  import { Button, Cover, CoverGrid, Dialog, Icon, Spinner } from "@stube/ui";
  import { retriesWithSameKey } from "./albums.ts";
  import MorePhotos from "./MorePhotos.svelte";
  import {
    faceUrl,
    isProblem,
    listPeople,
    mergePeople,
    type Person,
  } from "./people.ts";
  import { peopleTexts } from "./texts/people-en.ts";

  /** Chooses who else is the same person, asks, and makes one of both. */
  let {
    open = $bindable(false),
    api,
    signal,
    person,
    onmerged,
  }: {
    open?: boolean;
    api: ApiAccess;
    signal: AbortSignal;
    /** Who stays and gets the photos of the other. */
    person: Person;
    onmerged: (merged: Person) => void;
  } = $props();

  const all = peopleTexts();
  const texts = all.same;
  let others: readonly Person[] | null = $state.raw(null);
  let nextCursor: string | null = $state(null);
  let reading: "idle" | "loading" | "error" = $state("idle");
  let chosen: Person | null = $state.raw(null);
  let saving = $state(false);
  let message: string | null = $state(null);
  /** The key for each of them while an answer is missing, also after Back: the merge may be done. */
  let keys: Readonly<Record<string, string>> = {};
  let body: HTMLElement | undefined = $state();
  /** Counts the openings; an answer for an earlier one is dropped. */
  let session = 0;

  $effect(() => {
    if (!open) return;
    untrack(() => {
      session += 1;
      others = null;
      nextCursor = null;
      chosen = null;
      message = null;
      reading = "idle";
      void more();
    });
  });

  async function more(): Promise<void> {
    if (reading === "loading") return;
    const mine = session;
    reading = "loading";
    try {
      const page = await listPeople(api, nextCursor, signal);
      if (mine !== session) return;
      const known = new Set([person.id, ...(others ?? []).map(({ id }) => id)]);
      others = [
        ...(others ?? []),
        ...page.items.filter(({ id }) => !known.has(id)),
      ];
      nextCursor = page.nextCursor;
      reading = "idle";
    } catch {
      if (!signal.aborted && mine === session) reading = "error";
    }
  }

  async function choose(id: string): Promise<void> {
    chosen = others?.find((other) => other.id === id) ?? null;
    message = null;
    await tick();
    body?.querySelector<HTMLElement>("[data-question]")?.focus();
  }

  async function back(): Promise<void> {
    const from = chosen;
    chosen = null;
    message = null;
    await tick();
    if (from)
      body
        ?.querySelector<HTMLElement>(`[data-other="${CSS.escape(from.id)}"]`)
        ?.focus();
  }

  async function merge(): Promise<void> {
    if (!chosen || saving) return;
    const { id } = chosen;
    const key = keys[id] ?? crypto.randomUUID();
    keys = { ...keys, [id]: key };
    saving = true;
    message = null;
    try {
      const merged = await mergePeople(api, person, chosen, key, signal);
      open = false;
      onmerged(merged);
    } catch (error) {
      if (signal.aborted) return;
      if (!retriesWithSameKey(error))
        keys = { ...keys, [id]: crypto.randomUUID() };
      message = isProblem(error, 404) ? texts.gone : texts.failed;
    } finally {
      saving = false;
    }
  }
</script>

<Dialog bind:open title={chosen ? texts.question : texts.title} locked={saving}>
  <div class="body" bind:this={body}>
    {#if chosen}
      <div class="both">
        {#each [person, chosen] as one (one.id)}
          <figure>
            <Cover src={faceUrl(api, one)} icon="people" shape="round" />
            <figcaption>{one.name ?? all.unnamed}</figcaption>
          </figure>
        {/each}
      </div>
      <p data-question tabindex="-1">
        {texts.detail(person.name ?? null, chosen.name ?? null)}
      </p>
      <div role="alert">
        {#if message}<p class="fault">
            <Icon name="error" size="sm" />{message}
          </p>{/if}
      </div>
    {:else}
      <p>{texts.about}</p>
      {#if others === null && reading === "loading"}
        <Spinner label={all.loading} />
      {:else if others?.length === 0 && nextCursor === null}
        <p>{texts.nobody}</p>
      {/if}
      {#if others?.length}
        <CoverGrid
          items={others.map((other) => ({
            key: other.id,
            title: other.name ?? all.unnamed,
            cover: faceUrl(api, other),
          }))}
          icon="people"
          shape="round"
          keyAttribute="data-other"
          onopen={(id: string) => void choose(id)}
        />
      {/if}
      {#if nextCursor !== null || (others === null && reading === "error")}
        <MorePhotos
          now={reading}
          problem={others ? all.moreFailed : all.failed}
          says
          after={nextCursor}
          onmore={more}
        />
      {/if}
    {/if}
  </div>
  {#snippet actions()}
    {#if chosen}
      <Button disabled={saving} onclick={back}>{texts.back}</Button>
      <Button variant="danger" loading={saving} onclick={merge}>
        {texts.confirm}
      </Button>
    {:else}
      <Button
        onclick={() => {
          open = false;
        }}
      >
        {all.name.cancel}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .body {
    display: grid;
    gap: var(--space-4);
  }
  .both {
    display: flex;
    gap: var(--space-6);
    justify-content: center;
  }
  figure {
    inline-size: calc(var(--space-16) * 1.5);
    margin: 0;
    text-align: center;
  }
  figcaption {
    margin-block-start: var(--space-2);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    overflow-wrap: anywhere;
  }
  p {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  p:focus {
    outline: none;
  }
  p:focus-visible {
    border-radius: var(--radius-sm);
    box-shadow: var(--focus-ring);
  }
  .fault {
    display: flex;
    gap: var(--space-1);
    align-items: center;
    color: var(--danger);
  }
</style>
