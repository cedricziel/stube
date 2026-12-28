<script lang="ts">
  import { Button } from "@stube/ui";
  import { dateFormat, lastDay, type Occurrence } from "./month.ts";

  let {
    day,
    events,
    locale,
    zone,
    move,
    remove,
  }: {
    day: string;
    events: Occurrence[];
    locale: string;
    zone: string;
    move: (event: Occurrence) => void;
    remove: (event: Occurrence) => void;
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
      <li>
        <strong>{title}</strong>
        <time datetime={event.start}>{when(event)}</time>
        {#if event.place}<span class="place">{event.place}</span>{/if}
        {#if event.changed}<span class="mark">Changed</span>
        {:else if event.repeats && !event.too_often}
          <span class="mark">Repeats</span>
        {/if}
        <span class="actions">
          {#if event.repeats && !event.all_day && !event.too_often}
            <Button
              variant="quiet"
              size="sm"
              aria-label={`Move ${title}, ${when(event)}`}
              onclick={() => {
                move(event);
              }}
            >
              Move
            </Button>
          {/if}
          <Button
            variant="quiet"
            size="sm"
            aria-label={`Delete ${title}, ${when(event)}`}
            onclick={() => {
              remove(event);
            }}
          >
            Delete
          </Button>
        </span>
      </li>
    {/each}
  </ol>
{:else}
  <p>No events on this day</p>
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
  .mark {
    color: var(--accent-ink);
    font: var(--type-label);
  }
  .actions {
    display: flex;
    gap: var(--space-1);
    margin-inline-start: calc(-1 * var(--space-3));
  }
</style>
