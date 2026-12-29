<script lang="ts">
  import { Icon } from "@stube/ui";
  import { colours, type Calendar } from "./api.ts";
  import { dateFormat, lastDay, type Occurrence } from "./month.ts";

  let {
    day,
    events,
    locale,
    zone,
    places,
    hiding,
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
    /** Opens an event to read, change or delete it. */
    open: (event: Occurrence) => void;
  } = $props();

  const clock = $derived(
    new Intl.DateTimeFormat(locale, { timeZone: zone, timeStyle: "short" }),
  );
  const date = $derived(dateFormat(locale, { day: "numeric", month: "short" }));

  /** The start or end, with its date when that is another day. */
  const moment = (value: string) => {
    const time = clock.format(new Date(value));
    const on = value.slice(0, 10);
    return on === day ? time : `${date(on)}, ${time}`;
  };
  function when(event: Occurrence) {
    if (event.too_often) return "Repeats too often to show";
    if (event.all_day) {
      const last = lastDay(event);
      return last === event.start
        ? "All day"
        : `All day · ${date(event.start)} – ${date(last)}`;
    }
    return event.start === event.end
      ? moment(event.start)
      : `${moment(event.start)} – ${moment(event.end)}`;
  }
</script>

{#if events.length}
  <ol>
    {#each events as event, index (index)}
      {@const title = event.title || "Untitled"}
      {@const place = places.find(({ id }) => id === event.calendar)}
      <li>
        <button
          type="button"
          data-event={`${event.id} ${event.recurrence_id ?? ""}`}
          onclick={() => {
            open(event);
          }}
        >
          {title}
        </button>
        <time datetime={event.start}>{when(event)}</time>
        {#if event.place}<span class="place">{event.place}</span>{/if}
        {#if place}
          <span class="calendar" style={colours(place)}>
            {#if place.kind === "private"}<Icon name="lock" size="sm" />{/if}
            {place.name}
          </span>
        {/if}
        {#if event.changed}<span class="mark">Changed</span>
        {:else if event.repeats && !event.too_often}
          <span class="mark">Repeats</span>
        {/if}
        <span class="opens"><Icon name="chevron-right" size="sm" /></span>
      </li>
    {/each}
  </ol>
{:else}
  <p>
    {hiding ? "No events in the calendars you show" : "No events on this day"}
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
  .mark {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--accent-ink);
    font: var(--type-label);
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
  li:hover {
    background: var(--surface-hover);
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
    inset: 0;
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
