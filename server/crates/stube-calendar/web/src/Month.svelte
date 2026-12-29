<script lang="ts">
  import { Icon } from "@stube/ui";
  import { tick } from "svelte";
  import { colours, type Calendar } from "./api.ts";
  import {
    addDays,
    addMonths,
    dateFormat,
    type Occurrence,
    weeks,
  } from "./month.ts";

  let {
    selected,
    today,
    firstDay,
    locale,
    label,
    events,
    incomplete,
    places,
    choose,
  }: {
    /** The chosen day. Its month is shown. */
    selected: string;
    today: string;
    /** 0 for Sunday to 6 for Saturday. */
    firstDay: number;
    locale: string;
    label: string;
    /** What happens on each day. `undefined` while it is not known. */
    events: Map<string, Occurrence[]> | undefined;
    /** Events are missing, so that a number is not a fact. */
    incomplete: boolean;
    /** The calendars of this person, for the colour and the lock. */
    places: Calendar[];
    choose: (day: string) => void;
  } = $props();

  let grid: HTMLTableElement;
  const month = $derived(selected.slice(0, 7));
  const rows = $derived(weeks(selected, firstDay));
  const long = $derived(dateFormat(locale, { dateStyle: "full" }));
  const short = $derived(dateFormat(locale, { weekday: "short" }));
  const weekday = $derived(dateFormat(locale, { weekday: "long" }));
  const number = $derived(dateFormat(locale, { day: "numeric" }));

  function announce(day: string) {
    const count = events?.get(day)?.length ?? 0;
    const known = `${String(count)} ${count === 1 ? "event" : "events"}`;
    const none = incomplete ? "events may be missing" : "no events";
    return [
      long(day),
      ...(day === today ? ["today"] : []),
      ...(events
        ? [count === 0 ? none : incomplete ? `at least ${known}` : known]
        : []),
    ].join(", ");
  }

  /** https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/examples/datepicker-dialog/ */
  function target(key: string) {
    const week = rows.find((week) => week.includes(selected)) ?? [];
    switch (key) {
      case "ArrowLeft":
        return addDays(selected, -1);
      case "ArrowRight":
        return addDays(selected, 1);
      case "ArrowUp":
        return addDays(selected, -7);
      case "ArrowDown":
        return addDays(selected, 7);
      case "Home":
        return week[0];
      case "End":
        return week[6];
      case "PageUp":
        return addMonths(selected, -1);
      case "PageDown":
        return addMonths(selected, 1);
      default:
        return undefined;
    }
  }

  async function onkeydown(event: KeyboardEvent) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    const day = target(event.key);
    if (!day) return;
    event.preventDefault();
    choose(day);
    await tick();
    grid.querySelector<HTMLElement>('[tabindex="0"]')?.focus();
  }
</script>

<table bind:this={grid} role="grid" aria-label={label} {onkeydown}>
  <thead>
    <tr>
      {#each rows[0] ?? [] as day (day)}
        <th scope="col" abbr={weekday(day)}>{short(day)}</th>
      {/each}
    </tr>
  </thead>
  <tbody>
    {#each rows as week (week[0])}
      <tr>
        {#each week as day (day)}
          {@const found = events?.get(day) ?? []}
          <td
            role="gridcell"
            aria-selected={day === selected}
            class:outside={!day.startsWith(month)}
            class:today={day === today}
            class:selected={day === selected}
          >
            <button
              type="button"
              tabindex={day === selected ? 0 : -1}
              aria-label={announce(day)}
              aria-current={day === today ? "date" : undefined}
              onclick={() => {
                choose(day);
              }}
            >
              {number(day)}
            </button>
            {#if found.length}
              <div class="titles">
                {#each found.slice(0, found.length > 3 ? 2 : 3) as event, index (index)}
                  {@const place = places.find(({ id }) => id === event.calendar)}
                  <span
                    class="title"
                    class:all-day={event.all_day}
                    style={colours(place)}
                  >
                    {#if place?.kind === "private"}
                      <Icon name="lock" size="sm" />
                    {/if}
                    {event.title || "Untitled"}
                  </span>
                {/each}
                {#if found.length > 3}<span>+{found.length - 2}</span>{/if}
              </div>
              <span class="count" aria-hidden="true">{found.length}</span>
            {/if}
          </td>
        {/each}
      </tr>
    {/each}
  </tbody>
</table>

<style>
  table {
    width: 100%;
    table-layout: fixed;
    border-collapse: collapse;
  }
  th {
    padding-block: var(--space-1);
    color: var(--ink-muted);
    font: var(--type-meta);
    text-align: center;
  }
  td {
    position: relative;
    height: 6rem;
    padding: var(--space-1);
    border: 1px solid var(--line);
    font: var(--type-meta);
    vertical-align: top;
  }
  td:hover {
    background: var(--surface-hover);
  }
  .outside {
    background: var(--surface-sunken);
    color: var(--ink-muted);
  }
  .selected {
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  button {
    min-width: var(--space-6);
    height: var(--space-6);
    padding: 0;
    border: none;
    border-radius: var(--radius-full);
    background: none;
    color: inherit;
    font: var(--type-label);
    cursor: pointer;
  }
  /* The whole day can be chosen. */
  button::after {
    position: absolute;
    inset: 0;
    content: "";
  }
  button:focus-visible {
    outline: none;
  }
  button:focus-visible::after {
    z-index: 1;
    box-shadow: var(--focus-ring);
  }
  .today button {
    background: var(--accent);
    color: var(--on-accent);
  }
  .titles {
    display: grid;
    gap: 2px;
    margin-top: 2px;
  }
  .titles span {
    padding-inline: var(--space-1);
  }
  .title {
    overflow: hidden;
    border-inline-start: var(--space-1) solid var(--edge);
    border-radius: var(--radius-sm);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .title :global(svg) {
    width: 1em;
    height: 1em;
    vertical-align: -0.125em;
  }
  .all-day {
    background: var(--ground);
    color: var(--ink);
  }
  .count {
    display: none;
  }
  @container calendar (inline-size < 560px) {
    td {
      height: calc(var(--control-lg) + var(--space-3));
      padding-inline: 0;
      text-align: center;
    }
    .titles {
      display: none;
    }
    .count {
      display: block;
      width: fit-content;
      min-width: var(--space-3);
      margin: 2px auto 0;
      padding-inline: var(--space-1);
      border-radius: var(--radius-full);
      background: var(--info-soft);
      color: var(--ink);
    }
  }
</style>
