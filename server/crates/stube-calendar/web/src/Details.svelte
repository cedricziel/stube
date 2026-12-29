<script lang="ts">
  import type { ModuleContext } from "@stube/sdk";
  import { Button } from "@stube/ui";
  import { onMount } from "svelte";
  import { audience, FORM, ofOther, type Calendar, type Opened } from "./api.ts";
  import { draftOf, emptyDraft, inWords } from "./form.ts";
  import { dateFormat } from "./month.ts";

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
  const locale = $derived(ctx.session.locale);
  /** All that differs from an empty event long ago, so its days are always there. */
  const words = $derived(
    opened.event
      ? inWords(
          emptyDraft("1800-01-01", zone),
          draftOf(opened.event, zone),
          locale,
          "By its own rule",
        ).filter(([name]) => name !== "Title")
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
        Only {dateFormat(locale, { dateStyle: "full" })(opened.day)}
      </p>
    {:else if opened.repeats}
      <p class="note">All days of this event. The dates are of the first one.</p>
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
      Stube cannot show the details of this event. The app that made it can.
    </p>
  {/if}
  <div class="end">
    <p class="note">
      You can see events in {place.name}, but not change them.
      {#if place.whose}
        Ask {place.whose} if you need to.
      {:else if ofOther(place)}
        Ask the person who shares it.
      {/if}
    </p>
    <p class="note">{audience(place, "this event")}</p>
    <div><Button onclick={done}>Close</Button></div>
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
