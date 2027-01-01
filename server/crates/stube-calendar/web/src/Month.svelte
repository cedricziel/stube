<script lang="ts">
  import { Icon } from "@stube/ui";
  import { tick } from "svelte";
  import { colours, isPrivate, type Calendar } from "./api.ts";
  import { birthdayWords } from "./birthdays.ts";
  import { keyOf } from "./item-actions.ts";
  import {
    addDays,
    addMonths,
    dateFormat,
    dayWords,
    type Occurrence,
    week,
    weeks,
  } from "./month.ts";
  import { texts } from "./texts/index.ts";

  /** So many calendars of a day have a dot. A cell of the smallest phone holds no more. */
  const DOTS = 3;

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
    strip = false,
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
    /** Only the week of the chosen day, for a window that has no room for hours. */
    strip?: boolean;
  } = $props();

  const uid = $props.id();
  let grid: HTMLTableElement;
  const month = $derived(selected.slice(0, 7));
  const rows = $derived(
    strip ? [week(selected, firstDay)] : weeks(selected, firstDay),
  );
  const words = $derived(dayWords(locale));
  const short = $derived(dateFormat(locale, { weekday: "short" }));
  const weekday = $derived(dateFormat(locale, { weekday: "long" }));
  const number = $derived(dateFormat(locale, { day: "numeric" }));

  /** https://www.w3.org/WAI/ARIA/apg/patterns/dialog-modal/examples/datepicker-dialog/ */
  function target(key: string) {
    const row = rows.find((days) => days.includes(selected)) ?? [];
    switch (key) {
      case "ArrowLeft":
        return addDays(selected, -1);
      case "ArrowRight":
        return addDays(selected, 1);
      // One week has nothing above or below, so these scroll the page.
      case "ArrowUp":
        return strip ? undefined : addDays(selected, -7);
      case "ArrowDown":
        return strip ? undefined : addDays(selected, 7);
      case "Home":
        return row[0];
      case "End":
        return row[6];
      case "PageUp":
        return strip ? addDays(selected, -7) : addMonths(selected, -1);
      case "PageDown":
        return strip ? addDays(selected, 7) : addMonths(selected, 1);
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
          {const found = $derived(events?.get(day) ?? [])}
          {const own = $derived(
            places.filter(({ id }) =>
              found.some(({ calendar }) => calendar === id),
            ),
          )}
          <td
            role="gridcell"
            aria-selected={day === selected}
            data-day={day}
            class={{
              outside: !strip && !day.startsWith(month),
              today: day === today,
              selected: day === selected,
            }}
          >
            <button
              type="button"
              tabindex={day === selected ? 0 : -1}
              aria-label={words(day, today, events, incomplete)}
              aria-current={day === today ? "date" : undefined}
              aria-describedby={own.length ? `${uid}-${day}` : undefined}
              onclick={() => {
                choose(day);
              }}
            >
              {number(day)}
            </button>
            {#if found.length}
              <div class="titles">
                {#each found.slice(0, found.length > 3 ? 2 : 3) as event, index (index)}
                  {const place = $derived(
                    places.find(({ id }) => id === event.calendar),
                  )}
                  <span
                    class={["title", { "all-day": event.all_day }]}
                    data-title={keyOf(event)}
                    style={colours(place)}
                  >
                    {#if event.birthday}
                      <Icon name="birthday" size="sm" />
                    {:else if isPrivate(place)}
                      <Icon name="lock" size="sm" />
                    {/if}
                    {#if event.cancelled}
                      <span class="name cancelled">
                        {event.title || texts().untitled}
                      </span>
                      <span class="cancelled-word">{texts().cancelled}</span>
                    {:else}
                      {event.title || texts().untitled}
                    {/if}
                    <!-- The cake says it to those who see it. -->
                    {#if event.birthday}
                      <span class="said">{birthdayWords(event)}</span>
                    {/if}
                  </span>
                {/each}
                {#if found.length > 3}<span>+{found.length - 2}</span>{/if}
              </div>
              <span class="count" aria-hidden="true">
                <span class="many">{found.length}</span>
                {#each own.slice(0, DOTS) as place (place.id)}
                  <span class="dot" style={colours(place)}></span>
                {/each}
              </span>
              <span hidden id={`${uid}-${day}`}>
                {own.map(({ name }) => name).join(", ")}
              </span>
            {/if}
          </td>
        {/each}
      </tr>
    {/each}
  </tbody>
</table>

<style>
  .titles .said {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    padding: 0;
  }
  /* Beside the list of the day it is as high as the window allows. */
  table {
    align-self: stretch;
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
    height: 4.5rem;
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
    /* A circle around the number, also when that is large. */
    min-width: max(var(--space-6), 1lh);
    height: max(var(--space-6), 1lh);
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
  .title .name.cancelled {
    text-decoration: line-through;
  }
  .cancelled-word {
    margin-inline-start: var(--space-1);
    color: var(--ink-muted);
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
  .dot {
    flex: none;
    width: 5px;
    height: 5px;
    border-radius: var(--radius-full);
    background: var(--edge);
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
      display: flex;
      align-items: center;
      justify-content: center;
      gap: 1px;
      margin-top: 2px;
    }
    .many {
      min-width: var(--space-3);
      margin-inline-end: 1px;
      padding-inline: 2px;
      border-radius: var(--radius-full);
      background: var(--info-soft);
      color: var(--ink);
    }
  }
</style>
