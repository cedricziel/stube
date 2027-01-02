<script lang="ts">
  import type { ModuleContext, ProblemError } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { onMount } from "svelte";
  import {
    audience,
    canChange,
    FORM,
    ofOther,
    subscribed,
    type Calendar,
    type Opened,
    type Outcome,
  } from "./api.ts";
  import Delete from "./Delete.svelte";
  import { draftOf, emptyDraft, inWords, whenWords } from "./form.ts";
  import { dateFormat } from "./month.ts";
  import { texts } from "./texts/index.ts";

  /** An event, or the days of it that were opened, to read. */
  let {
    ctx,
    opened,
    series,
    place,
    zone,
    opening,
    edit,
    removed,
    done,
  }: {
    ctx: ModuleContext;
    opened: Opened;
    /** The whole event behind one day of it, which says how it repeats. */
    series?: Opened | undefined;
    place: Calendar | undefined;
    /** The time zone of this device. */
    zone: string;
    /** The form is on its way. */
    opening: boolean;
    edit: () => void;
    removed: (result: Outcome, denied?: ProblemError) => Promise<void>;
    done: () => void;
  } = $props();
  const t = texts();
  const locale = $derived(ctx.session.locale);
  const inFull = $derived(dateFormat(locale, { dateStyle: "full" }));
  const one = $derived(
    opened.repeats && opened.recurrence !== null && !opened.following,
  );
  const changes = $derived(place !== undefined && canChange(place));
  /** What is set, by its name: all that differs from an empty event. */
  const wordsOf = (event: Opened["event"] | undefined) =>
    new Map(
      event
        ? inWords(
            emptyDraft("1800-01-01", zone),
            draftOf(event, zone),
            locale,
            t.repeat.custom,
          )
        : [],
    );
  const words = $derived(wordsOf(opened.event));
  const repeats = $derived(
    words.get(t.fields.repeats) ?? wordsOf(series?.event).get(t.fields.repeats),
  );
  let heading = $state<HTMLElement>();
  let deleting = $state(false);
  let removing = $state(false);

  onMount(() => {
    heading?.focus();
    // On a phone, and in Hub, Back goes to the route before this.
    return ctx.onRouteChange(({ path }) => {
      if (path === FORM) return;
      if (!deleting) {
        done();
        return;
      }
      // Back closes the question first, as Escape does.
      ctx.navigate(FORM);
      if (!removing) deleting = false;
    });
  });
</script>

{#snippet row(name: string, text: string | undefined)}
  {#if text}
    <dt>{name}</dt>
    <dd>{text}</dd>
  {/if}
{/snippet}
<article aria-labelledby="event-title">
  <div class="about">
    <h2 id="event-title" bind:this={heading} tabindex="-1">{opened.title}</h2>
    {#if opened.following}
      <p class="note">{t.event.following(inFull(opened.day))}</p>
    {:else if opened.repeats && !one}
      <p class="note">{t.event.allDays}</p>
    {/if}
  </div>
  {#if !opened.event}
    <p>
      {t.event.unreadable}
    </p>
  {/if}
  <dl>
    {#if opened.event}
      {const [when, note] = $derived(whenWords(opened.event, locale, zone))}
      <dt>{t.fields.when}</dt>
      <dd>
        {when}
        {#if note}<p class="note">{note}</p>{/if}
      </dd>
    {/if}
    {@render row(t.fields.place, words.get(t.fields.place))}
    {#if place}
      <dt>{t.fields.calendar}</dt>
      <dd>
        {place.name}
        <p class="note">{audience(place, "event")}</p>
      </dd>
    {/if}
    {@render row(t.fields.repeats, repeats)}
    {@render row(t.fields.reminders, words.get(t.fields.reminders))}
    {@render row(t.fields.notes, words.get(t.fields.notes))}
  </dl>
  <div class="end">
    {#if place && subscribed(place)}
      <p class="note">{t.event.subscribed}</p>
    {:else if place && !changes}
      <p class="note">
        {t.event.readOnly(place.name)}
        {#if place.whose}
          {t.event.ask(place.whose)}
        {:else if ofOther(place)}
          {t.event.askOwner}
        {/if}
      </p>
    {/if}
    <div class="actions">
      {#if changes}
        <Button variant="primary" loading={opening} onclick={edit}>
          {t.edit}
        </Button>
      {/if}
      <span class="close"><Button onclick={done}>{t.close}</Button></span>
      {#if changes}
        <Button variant="quiet" onclick={() => (deleting = true)}>
          {one
            ? t.menu.deleteOne
            : opened.following
              ? t.menu.deleteFollowing
              : t.menu.delete}
        </Button>
      {/if}
    </div>
  </div>
</article>
{#if deleting}
  <Delete
    {ctx}
    {opened}
    from={place}
    day={inFull(opened.day)}
    bind:busy={removing}
    done={async (result: Outcome, denied?: ProblemError) => {
      deleting = false;
      if (result !== "cancelled") await removed(result, denied);
    }}
  />
{/if}

<style>
  article {
    display: grid;
    gap: var(--space-4);
    width: 100%;
    max-width: 34rem;
    margin-inline: auto;
  }
  h2,
  p {
    margin: 0;
    overflow-wrap: anywhere;
  }
  h2 {
    font: var(--type-title);
  }
  h2:focus {
    outline: none;
  }
  .about {
    display: grid;
    gap: var(--space-1);
  }
  dl {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: var(--space-2) var(--space-4);
    margin: 0;
  }
  dt {
    font: var(--type-label);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
    white-space: pre-line;
  }
  dd p {
    margin-top: var(--space-1);
  }
  /* Large text on a phone leaves no room for words beside their names. */
  @container calendar (inline-size < 15em) {
    dl {
      grid-template-columns: minmax(0, 1fr);
      row-gap: var(--space-1);
    }
    dd {
      margin-bottom: var(--space-3);
    }
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  /* Delete stands at the end, or at the start of a line of its own. */
  .close {
    margin-inline-end: auto;
  }
  .end {
    display: grid;
    gap: var(--space-3);
    padding-top: var(--space-4);
    border-top: 1px solid var(--line);
  }
  .note {
    color: var(--ink-muted);
    font: var(--type-meta);
  }
</style>
