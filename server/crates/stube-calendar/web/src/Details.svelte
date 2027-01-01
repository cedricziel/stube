<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { onMount } from "svelte";
  import {
    audience,
    FORM,
    ofOther,
    subscribed,
    type Calendar,
    type Opened,
  } from "./api.ts";
  import { draftOf, emptyDraft, inWords } from "./form.ts";
  import { dateFormat } from "./month.ts";
  import { texts } from "./texts/index.ts";

  /** An event that this person can only see. */
  let {
    ctx,
    opened,
    place,
    zone,
    done,
  }: {
    ctx: ModuleContext;
    opened: Opened;
    place: Calendar;
    /** The time zone of this device. */
    zone: string;
    done: () => void;
  } = $props();
  const t = texts();
  const locale = $derived(ctx.session.locale);
  /** All that differs from an empty event long ago, so its days are always there. */
  const words = $derived(
    opened.event
      ? inWords(
          emptyDraft("1800-01-01", zone),
          draftOf(opened.event, zone),
          locale,
          t.repeat.custom,
        ).filter(([name]) => name !== t.fields.title)
      : [],
  );
  let heading = $state<HTMLElement>();

  onMount(() => {
    heading?.focus();
    // On a phone, and in Hub, Back goes to the route before this.
    return ctx.onRouteChange(({ path }) => {
      if (path !== FORM) done();
    });
  });
</script>

<article aria-labelledby="event-title">
  <div class="about">
    <h2 id="event-title" bind:this={heading} tabindex="-1">{opened.title}</h2>
    {#if opened.repeats && opened.recurrence !== null}
      <p class="note">
        {t.event.onlyDay(dateFormat(locale, { dateStyle: "full" })(opened.day))}
      </p>
    {:else if opened.repeats}
      <p class="note">{t.event.allDays}</p>
    {/if}
  </div>
  {#if opened.event}
    <dl>
      {#each words as [name, text] (name)}
        <dt>{name}</dt>
        <dd>{text}</dd>
      {/each}
    </dl>
  {:else}
    <p>
      {t.event.unreadable}
    </p>
  {/if}
  <div class="end">
    {#if subscribed(place)}
      <p class="note">{t.event.subscribed}</p>
    {:else}
      <p class="note">
        {t.event.readOnly(place.name)}
        {#if place.whose}
          {t.event.ask(place.whose)}
        {:else if ofOther(place)}
          {t.event.askOwner}
        {/if}
      </p>
    {/if}
    <p class="note">{audience(place, "event")}</p>
    <div><Button onclick={done}>{t.close}</Button></div>
  </div>
</article>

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
