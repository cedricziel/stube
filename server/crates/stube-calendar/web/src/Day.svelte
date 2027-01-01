<script lang="ts">
  import { Icon } from "@stube/ui";
  import { colours, isPrivate, type Calendar } from "./api.ts";
  import { keyOf } from "./item-actions.ts";
  import { timeWords, type Occurrence } from "./month.ts";
  import { texts } from "./texts/index.ts";

  let {
    day,
    events,
    locale,
    zone,
    places,
    hiding,
    incomplete,
    chosen,
    open,
  }: {
    day: string;
    events: Occurrence[];
    locale: string;
    zone: string;
    /** The calendars of this person, to say where each event is. */
    places: Calendar[];
    /** A calendar is not shown. */
    hiding: boolean;
    /** Events may be missing, so that none is not a fact. */
    incomplete: boolean;
    /** The key of the event that a link led to. */
    chosen: string | undefined;
    /** Opens an event to read, change or delete it. */
    open: (event: Occurrence) => void;
  } = $props();

  const t = texts();
  const when = $derived(timeWords(locale, zone));
</script>

{#if events.length}
  <ol>
    {#each events as event, index (index)}
      {const title = $derived(event.title || t.untitled)}
      {const place = $derived(places.find(({ id }) => id === event.calendar))}
      <li class={{ chosen: keyOf(event) === chosen }}>
        <button
          type="button"
          data-event={keyOf(event)}
          aria-current={keyOf(event) === chosen ? "true" : undefined}
          class={{ cancelled: event.cancelled }}
          aria-label={event.cancelled ? `${title}, ${t.cancelled}` : undefined}
          onclick={() => {
            open(event);
          }}
        >
          {title}
        </button>
        <time datetime={event.start}>{when(event, day)}</time>
        {#if event.place}<span class="place">{event.place}</span>{/if}
        {#if place}
          <span class="calendar" style={colours(place)}>
            {#if isPrivate(place)}<Icon name="lock" size="sm" />{/if}
            {#if event.birthday}<Icon name="birthday" size="sm" />{/if}
            {place.name}
          </span>
        {/if}
        {#if event.cancelled}
          <span class="mark cancelled-mark">{t.cancelled}</span>
        {/if}
        {#if event.changed}<span class="mark">{t.day.changed}</span>
        {:else if event.repeats && !event.too_often && !event.birthday}
          <span class="mark">{t.day.repeats}</span>
        {/if}
        <span class="opens"><Icon name="chevron-right" size="sm" /></span>
      </li>
    {/each}
  </ol>
{:else}
  <p>
    {incomplete ? t.day.emptyMaybe : hiding ? t.day.emptyShown : t.day.empty}
  </p>
{/if}

<style>
  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: grid;
    justify-items: start;
    gap: var(--space-1);
    padding-block: var(--space-3);
    padding-inline-end: var(--space-6);
    border-top: 1px solid var(--line);
    overflow-wrap: anywhere;
  }
  p {
    margin-block: var(--space-2);
  }
  p,
  time,
  .place {
    color: var(--ink-muted);
  }
  /* The name says it. The edge only helps to find it. */
  .calendar {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    padding-inline: var(--space-2);
    border-inline-start: var(--space-1) solid var(--edge);
    border-radius: var(--radius-xs);
    background: var(--ground);
    font: var(--type-label);
  }
  button.cancelled {
    text-decoration: line-through;
  }
  .mark {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--accent-ink);
    font: var(--type-label);
  }
  .mark.cancelled-mark {
    color: var(--danger);
  }
  /* The whole row opens the event, and the title names it. */
  li {
    position: relative;
  }
  .opens {
    position: absolute;
    inset-block-start: var(--space-3);
    inset-inline-end: 0;
    color: var(--ink-muted);
  }
  .chosen {
    --row: var(--accent-soft);
  }
  li:hover {
    --row: var(--surface-hover);
  }
  /* The ground has room beside the words, which stay where they are. */
  .chosen,
  li:hover {
    background: var(--row);
    box-shadow:
      calc(-1 * var(--space-2)) 0 var(--row),
      var(--space-2) 0 var(--row);
  }
  button {
    padding: 0;
    border: 0;
    border-radius: var(--radius-xs);
    background: none;
    color: var(--ink);
    font: var(--type-label);
    text-align: start;
    cursor: pointer;
    overflow-wrap: anywhere;
  }
  button::after {
    position: absolute;
    inset: 0 calc(-1 * var(--space-2));
    content: "";
  }
  button:focus-visible {
    outline: none;
  }
  button:focus-visible::after {
    border-radius: var(--radius-xs);
    box-shadow: var(--focus-ring);
  }
</style>
