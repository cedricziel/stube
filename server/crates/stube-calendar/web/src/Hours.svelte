<script lang="ts">
  import { Icon } from "@stube/ui";
  import { onMount } from "svelte";
  import { colours, type Calendar } from "./api.ts";
  import { bars, blocks, DAY } from "./layout.ts";
  import { clockMinutes, dateFormat, timeWords, type Occurrence } from "./month.ts";

  let {
    days,
    today,
    locale,
    zone,
    events,
    places,
    open,
    list,
  }: {
    days: string[];
    today: string;
    locale: string;
    zone: string;
    /** What happens on each day. `undefined` while it is not known. */
    events: Map<string, Occurrence[]> | undefined;
    /** The calendars of this person, for the colour and the name. */
    places: Calendar[];
    /** Opens an event to read, change or delete it. */
    open: (event: Occurrence) => void;
    /** Shows everything on a day as a list. */
    list: (day: string) => void;
  } = $props();

  /** Events beside each other, and lines above the hours, before the rest is counted. */
  const LANES = $derived(days.length === 1 ? 4 : 3);
  const LINES = 3;
  /** A little before seven, so that the hour itself can be read. */
  const OPENS_AT = 7 * 60 - 15;

  let scroller: HTMLElement;
  let now = $state(clockMinutes(Date.now(), "UTC"));
  const long = $derived(dateFormat(locale, { dateStyle: "full" }));
  const when = $derived(timeWords(locale, zone));
  const hour = $derived.by(() => {
    const format = new Intl.DateTimeFormat(locale, {
      hour: "numeric",
      timeZone: "UTC",
    });
    return (n: number) => format.format(n * 3_600_000);
  });
  const above = $derived(bars(events ?? new Map<string, Occurrence[]>(), days, LINES));
  const columns = $derived(
    days.map((day, n) => ({
      day,
      ...(above.days[n] ?? { bars: [], more: 0 }),
      hours: blocks(events?.get(day) ?? [], day, LANES),
    })),
  );

  const place = (event: Occurrence) =>
    places.find(({ id }) => id === event.calendar);

  /** All that the picture says, in words. */
  function words(event: Occurrence, day: string, before: boolean, after: boolean) {
    return [
      event.title || "Untitled",
      when(event, day),
      place(event)?.name,
      event.place,
      before ? "continues from the day before" : undefined,
      after ? "continues on the next day" : undefined,
      event.changed
        ? "changed"
        : event.repeats && !event.too_often
          ? "repeats"
          : undefined,
    ]
      .filter(Boolean)
      .join(", ");
  }
  const key = (event: Occurrence) =>
    `${event.id} ${event.recurrence_id ?? ""}`;

  onMount(() => {
    const tick = () => (now = clockMinutes(Date.now(), zone));
    tick();
    const timer = setInterval(tick, 30_000);
    return () => {
      clearInterval(timer);
    };
  });

  /** The days that the grid was opened at. A person who has scrolled since is left alone. */
  let opened = "";
  $effect(() => {
    if (!events || days.join() === opened) return;
    opened = days.join();
    const first = columns.flatMap(({ hours }) =>
      hours.blocks.map(({ top }) => top),
    );
    const from = Math.min(OPENS_AT, ...first);
    const height = scroller.querySelector(".day")?.clientHeight ?? 0;
    scroller.scrollTop = (height * from) / DAY;
  });
</script>

{#snippet face(event: Occurrence, day: string, short: boolean)}
  {@const where = place(event)}
  <span class="text" class:short>
    <span class="title">
      {#if where?.kind === "private"}<Icon name="lock" size="sm" />{/if}
      {event.title || "Untitled"}
    </span>
    <span>{when(event, day)}</span>
    {#if where && !short}<span>{where.name}</span>{/if}
  </span>
{/snippet}

<!-- The hours scroll with the arrow keys, also when no event is there to focus. -->
<!-- svelte-ignore a11y_no_noninteractive_tabindex -->
<div
  class="hours"
  class:single={days.length === 1}
  bind:this={scroller}
  role="region"
  aria-label="Hours"
  tabindex="0"
  style:--lines={above.lines}
>
  <div class="clock" aria-hidden="true">
    <div class="above"></div>
    <div class="day">
      {#each { length: 23 }, n (n)}
        <span style:--top={(n + 1) * 60}>{hour(n + 1)}</span>
      {/each}
    </div>
  </div>
  {#each columns as { day, bars, more, hours }, n (n)}
    <div class="column" class:today={day === today}>
      <div role="list" aria-label={long(day)}>
        <div class="above">
          {#each bars as { event, line, span, before, after } (key(event))}
            <div role="listitem" class="bar" style:--line={line}>
              <button
                type="button"
                class:before
                class:after
                style={colours(place(event))}
                data-event={key(event)}
                tabindex={span ? 0 : -1}
                aria-label={words(event, day, before, after)}
                onclick={() => {
                  open(event);
                }}
              >
                {#if span}
                  <span class="over" style:--span={span}>
                    {#if place(event)?.kind === "private"}
                      <Icon name="lock" size="sm" />
                    {/if}
                    {event.title || "Untitled"}
                  </span>
                {/if}
              </button>
            </div>
          {/each}
          {#if more}
            <div role="listitem" class="bar" style:--line={LINES}>
              <button
                type="button"
                class="more"
                aria-label={`${String(more)} more on ${long(day)}`}
                onclick={() => {
                  list(day);
                }}
              >
                +{more}
              </button>
            </div>
          {/if}
        </div>
        <div class="day">
          {#each hours.blocks as { event, top, height, lane, lanes, before, after } (key(event))}
            <div
              role="listitem"
              class="block"
              style:--top={top}
              style:--height={height}
              style:--lane={lane}
              style:--lanes={lanes}
            >
              <button
                type="button"
                class:before
                class:after
                style={colours(place(event))}
                data-event={key(event)}
                aria-label={words(event, day, before, after)}
                onclick={() => {
                  open(event);
                }}
              >
                {@render face(event, day, height < 50)}
              </button>
            </div>
          {/each}
          {#each hours.more as { top, height, lane, lanes, count } (top)}
            <div
              role="listitem"
              class="block"
              style:--top={top}
              style:--height={height}
              style:--lane={lane}
              style:--lanes={lanes}
            >
              <button
                type="button"
                class="more"
                aria-label={`${String(count)} more on ${long(day)}`}
                onclick={() => {
                  list(day);
                }}
              >
                +{count}
              </button>
            </div>
          {/each}
          {#if day === today}
            <div class="now" aria-hidden="true" style:--top={now}></div>
          {/if}
        </div>
      </div>
    </div>
  {/each}
</div>

<style>
  .hours {
    --hour: 3rem;
    --line-height: 1.75rem;
    display: flex;
    /* The columns are as high as a day, so that the row above the hours stays in view. */
    align-items: flex-start;
    flex: 1 1 24rem;
    min-height: 24rem;
    overflow: hidden auto;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    font: var(--type-meta);
  }
  .hours:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .clock {
    flex: none;
    width: 3.5rem;
    color: var(--ink-muted);
  }
  .column {
    flex: 1 1 0;
    min-width: 0;
    border-inline-start: 1px solid var(--line);
  }
  .above {
    position: sticky;
    z-index: 2;
    top: 0;
    height: calc(var(--lines) * var(--line-height));
    border-bottom: 1px solid var(--line);
    background: var(--surface);
  }
  .day {
    position: relative;
    height: calc(24 * var(--hour));
    background: repeating-linear-gradient(
      to bottom,
      transparent 0 calc(var(--hour) - 1px),
      var(--line) calc(var(--hour) - 1px) var(--hour)
    );
  }
  .clock .day {
    background: none;
  }
  .clock span {
    position: absolute;
    inset-block-start: calc(var(--hour) * var(--top) / 60);
    inset-inline: 0 var(--space-2);
    text-align: end;
    white-space: nowrap;
    translate: 0 -50%;
  }
  .bar {
    position: absolute;
    inset-block-start: calc(var(--line) * var(--line-height) + 1px);
    inset-inline: 0;
    height: calc(var(--line-height) - 2px);
  }
  .block {
    position: absolute;
    inset-block-start: calc(var(--hour) * var(--top) / 60);
    inset-inline-start: calc(100% * var(--lane) / var(--lanes));
    width: calc(100% / var(--lanes));
    height: calc(var(--hour) * var(--height) / 60);
    padding: 0 1px 1px;
    box-sizing: border-box;
  }
  button {
    display: block;
    box-sizing: border-box;
    width: 100%;
    height: 100%;
    padding: 0 var(--space-1);
    overflow: hidden;
    border: 0;
    border-inline-start: var(--space-1) solid var(--edge);
    border-radius: var(--radius-sm);
    background: var(--ground);
    color: var(--ink);
    font: inherit;
    text-align: start;
    cursor: pointer;
  }
  .block button {
    display: flex;
    align-items: flex-start;
  }
  button:hover {
    box-shadow: inset 0 0 0 1px var(--edge);
  }
  button:focus-visible {
    position: relative;
    z-index: 1;
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .text {
    display: grid;
    min-width: 0;
    padding-block: 2px;
    overflow-wrap: anywhere;
  }
  /* No room for a second line. */
  .short {
    display: flex;
    gap: var(--space-2);
    padding-block: 0;
    white-space: nowrap;
  }
  .title {
    font: var(--type-label);
  }
  button :global(svg) {
    width: 1em;
    height: 1em;
    vertical-align: -0.125em;
  }
  /* The title lies above all days of the event, and each day can be chosen. */
  .bar button {
    overflow: visible;
  }
  .over {
    position: absolute;
    z-index: 1;
    inset-inline-start: var(--space-2);
    width: calc(100% * var(--span) - var(--space-3));
    overflow: hidden;
    line-height: calc(var(--line-height) - 2px);
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }
  /* A cut end has no corner. The words of the event say that it goes on. */
  .bar .before {
    border-inline-start: 0;
    border-start-start-radius: 0;
    border-end-start-radius: 0;
  }
  .bar .after {
    border-start-end-radius: 0;
    border-end-end-radius: 0;
  }
  .block .before {
    border-block-start: 1px dashed var(--edge);
    border-start-start-radius: 0;
    border-start-end-radius: 0;
  }
  .block .after {
    border-block-end: 1px dashed var(--edge);
    border-end-start-radius: 0;
    border-end-end-radius: 0;
  }
  .more {
    border: 1px solid var(--line-strong);
    background: var(--surface-raised);
    text-align: center;
  }
  .block .more {
    justify-content: center;
    padding: 2px 0;
  }
  .now {
    position: absolute;
    z-index: 1;
    inset-block-start: calc(var(--hour) * var(--top) / 60);
    inset-inline: 0;
    border-block-start: 2px solid var(--danger);
    pointer-events: none;
  }
  /* The least block is half an hour: 44 pixels for a finger. */
  @media (pointer: coarse) {
    .single {
      --hour: 5.5rem;
      --line-height: 2.75rem;
    }
  }
</style>
