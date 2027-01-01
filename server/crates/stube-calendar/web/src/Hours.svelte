<script lang="ts">
  import { Button, Icon } from "@stube/ui";
  import { onMount, tick } from "svelte";
  import { colours, isPrivate, type Calendar } from "./api.ts";
  import { keyOf, keysOf } from "./item-actions.ts";
  import { bars, blocks, DAY } from "./layout.ts";
  import {
    addDays,
    clockMinutes,
    dateFormat,
    dayWords,
    timeWords,
    weekday,
    type Occurrence,
  } from "./month.ts";
  import { texts } from "./texts/index.ts";

  let {
    days,
    selected,
    today,
    locale,
    zone,
    events,
    incomplete,
    places,
    chosen,
    choose,
    enter,
    open,
    list,
    add,
  }: {
    /** One day, or those of a week. */
    days: string[];
    /** The chosen day. In a work week it can be on the weekend. */
    selected: string;
    today: string;
    locale: string;
    zone: string;
    /** What happens on each day. `undefined` while it is not known. */
    events: Map<string, Occurrence[]> | undefined;
    /** Events are missing, so that a number is not a fact. */
    incomplete: boolean;
    /** The calendars of this person, for the colour and the name. */
    places: Calendar[];
    /** The key of the event that a link led to. */
    chosen: string | undefined;
    choose: (day: string) => void;
    /** Shows a day of the week alone. */
    enter: (day: string) => void;
    /** Opens an event to read, change or delete it. */
    open: (event: Occurrence, day: string) => void;
    /** Shows everything on a day as a list. */
    list: (day: string) => void;
    /** Starts a new event at an hour. None for someone who can change no calendar. */
    add: ((day: string, start: string) => void) | undefined;
  } = $props();

  /** Events beside each other, and lines above the hours, before the rest is counted. */
  const LANES = $derived(days.length === 1 ? 4 : 3);
  const LINES = 3;
  /** A little before seven, so that the hour itself can be read. */
  const OPENS_AT = 7 * 60 - 15;

  const t = texts();
  let scroller: HTMLElement;
  let now = $state(clockMinutes(Date.now(), "UTC"));
  const long = $derived(dateFormat(locale, { dateStyle: "full" }));
  const short = $derived(dateFormat(locale, { weekday: "short" }));
  const number = $derived(dateFormat(locale, { day: "numeric" }));
  const named = $derived(dayWords(locale));
  const when = $derived(timeWords(locale, zone));
  /** The day that Tab reaches. */
  const stop = $derived(days.includes(selected) ? selected : days[0]);
  const hour = $derived.by(() => {
    const format = new Intl.DateTimeFormat(locale, {
      hour: "numeric",
      timeZone: "UTC",
    });
    return (n: number) => format.format(n * 3_600_000);
  });
  const above = $derived(
    bars(events ?? new Map<string, Occurrence[]>(), days, LINES),
  );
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
  function words(
    event: Occurrence,
    day: string,
    before: boolean,
    after: boolean,
  ) {
    return [
      event.title || t.untitled,
      event.cancelled ? t.cancelled : undefined,
      when(event, day),
      place(event)?.name,
      event.place,
      before ? t.hours.before : undefined,
      after ? t.hours.after : undefined,
      event.changed
        ? t.hours.changed
        : event.repeats && !event.too_often && !event.birthday
          ? t.hours.repeats
          : undefined,
    ]
      .filter(Boolean)
      .join(", ");
  }
  /** The days are one tab stop, as in the month. */
  function target(key: string) {
    const shown = days.map(weekday);
    const next = (by: number) => {
      let day = addDays(selected, by);
      while (!shown.includes(weekday(day))) day = addDays(day, by);
      return day;
    };
    switch (key) {
      case "ArrowLeft":
        return next(-1);
      case "ArrowRight":
        return next(1);
      case "Home":
        return days[0];
      case "End":
        return days.at(-1);
      case "PageUp":
        return addDays(selected, -7);
      case "PageDown":
        return addDays(selected, 7);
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
    scroller.querySelector<HTMLElement>('[data-day][tabindex="0"]')?.focus();
  }

  /** What the press began on, or closed, is not an empty hour. */
  let pressed = false;
  function onpointerdown(event: PointerEvent) {
    const [on] = event.composedPath();
    const inside = scroller.getRootNode() as Document | ShadowRoot;
    pressed =
      on instanceof Element &&
      on.matches("[data-hours]") &&
      ![inside, document].some((root) =>
        root.querySelector(
          "[role=menu]:popover-open, [popover=auto]:popover-open",
        ),
      );
  }

  function addAt(event: MouseEvent, day: string) {
    const column = event.currentTarget as HTMLElement;
    if (!pressed || !events || event.target !== column) return;
    const { top, height } = column.getBoundingClientRect();
    const hit = Math.floor(((event.clientY - top) / height) * 24);
    const start = String(Math.min(Math.max(hit, 0), 23)).padStart(2, "0");
    add?.(day, `${start}:00`);
  }

  onMount(() => {
    const move = () => (now = clockMinutes(Date.now(), zone));
    move();
    const timer = setInterval(move, 30_000);
    return () => {
      clearInterval(timer);
    };
  });

  /** The timed events that are wholly above or below what is seen, the nearest one first. */
  interface Outside {
    keys: string[];
    top: number;
  }
  const NONE: Outside = { keys: [], top: 0 };
  let earlier = $state.raw(NONE);
  let later = $state.raw(NONE);
  /** The room that the names of the days and the all-day events take above the hours. */
  let cover = $state(0);

  function measure() {
    // Also called a tick after a change, when the grid may be gone.
    const grid = scroller as HTMLElement | undefined;
    const day = grid?.querySelector<HTMLElement>(".day");
    if (!day?.clientHeight) return;
    cover =
      day.getBoundingClientRect().top -
      scroller.getBoundingClientRect().top +
      scroller.scrollTop;
    const minutes = (pixels: number) => (pixels / day.clientHeight) * DAY;
    // Half a pixel is not a part of an event that anyone sees.
    const from = minutes(scroller.scrollTop + 0.5);
    const to = minutes(
      scroller.scrollTop + scroller.clientHeight - cover - 0.5,
    );
    const timed = columns.flatMap(({ hours }) => [
      ...hours.blocks.map(({ top, height, event }) => ({
        top,
        height,
        keys: [keyOf(event)],
      })),
      ...hours.more.map(({ top, height, held }) => ({
        top,
        height,
        keys: held.map(keyOf),
      })),
    ]);
    const outside = (found: typeof timed): Outside => ({
      keys: [...new Set(found.flatMap(({ keys }) => keys))],
      top: found[0]?.top ?? 0,
    });
    earlier = outside(
      timed
        .filter(({ top, height }) => top + height <= from)
        .sort((a, b) => b.top - a.top),
    );
    later = outside(
      timed.filter(({ top }) => top >= to).sort((a, b) => a.top - b.top),
    );
  }

  /** Scrolls to the nearest of them and takes the focus there, as the button may be gone then. */
  async function reach({ keys, top }: Outside) {
    scrollTo(top - 60);
    measure();
    await tick();
    const found = [
      ...scroller.querySelectorAll<HTMLElement>(
        ".block [data-event], [data-held]",
      ),
    ];
    found
      .find((each) => keysOf(each).includes(keys[0] ?? ""))
      ?.focus({ preventScroll: true });
  }

  onMount(() => {
    const resized = new ResizeObserver(measure);
    resized.observe(scroller);
    return () => {
      resized.disconnect();
    };
  });

  $effect(() => {
    if (columns.length) void tick().then(measure);
  });

  /** The days that the grid was opened at. A person who has scrolled since is left alone. */
  let opened = "";
  $effect(() => {
    if (!events || days.join() === opened) return;
    opened = days.join();
    // What goes on from the day before does not say when this day starts.
    const starts = columns.flatMap(({ hours }) =>
      hours.blocks.filter(({ before }) => !before).map(({ top }) => top),
    );
    if (days.includes(today)) showNow();
    else if (starts.length) scrollTo(Math.min(...starts) - 60);
    else scrollTo(OPENS_AT);
  });
  function scrollTo(minute: number) {
    const height = scroller.querySelector(".day")?.clientHeight ?? 0;
    scroller.scrollTop = (height * minute) / DAY;
  }
  /** Today, from an hour before now. */
  export function showNow() {
    // A work week has no Sunday.
    if (!days.includes(today)) return;
    scrollTo(clockMinutes(Date.now(), zone) - 60);
  }
</script>

{#snippet face(event: Occurrence, day: string, height: number)}
  {const where = $derived(place(event))}
  <span class={["text", { short: height < 50 }]}>
    <span class="title">
      {#if isPrivate(where)}<Icon name="lock" size="sm" />{/if}
      {#if event.cancelled}
        <span class="strike">{event.title || t.untitled}</span>
        <span class="cancelled-word">{t.cancelled}</span>
      {:else}
        {event.title || t.untitled}
      {/if}
    </span>
    <span>{when(event, day)}</span>
    {#if where && height >= (days.length === 1 ? 50 : 120)}<span>
        {where.name}
      </span>{/if}
  </span>
{/snippet}

<!-- First of all listeners, so that a menu which this press closes is still open. -->
<svelte:window onpointerdowncapture={onpointerdown} />

<div class="frame">
  {#if earlier.keys.length}
    <div class="edge" style:top="{cover}px">
      <Button size="sm" onclick={() => void reach(earlier)}>
        {t.hours.earlier(earlier.keys.length)}
      </Button>
    </div>
  {/if}
  <!-- The hours scroll with the arrow keys, also when no event is there to focus. -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class={["hours", { single: days.length === 1 }]}
    bind:this={scroller}
    role="region"
    onscroll={measure}
    aria-label={t.hours.label}
    tabindex="0"
    style:--lines={above.lines}
  >
    <div class="clock" aria-hidden="true">
      {#if days.length > 1}<div class="head"></div>{/if}
      <div class="above"></div>
      <div class="day">
        {#each { length: 23 }, n (n)}
          <span style:--top={(n + 1) * 60}>{hour(n + 1)}</span>
        {/each}
      </div>
    </div>
    {#each columns as { day, bars, more, hours }, n (n)}
      <div class="column" style:--after={days.length - n}>
        {#if days.length > 1}
          <div class="head">
            <button
              type="button"
              class={[
                "name",
                { today: day === today, selected: day === selected },
              ]}
              data-day={day}
              tabindex={day === stop ? 0 : -1}
              aria-label={named(day, today, events, incomplete)}
              aria-current={day === today ? "date" : undefined}
              {onkeydown}
              onclick={() => {
                enter(day);
              }}
            >
              <span class="number">{number(day)}</span>
            </button>
            <span class="weekday" aria-hidden="true">{short(day)}</span>
          </div>
        {/if}
        <div role="list" aria-label={long(day)}>
          <div class="above" data-empty={day}>
            {#each bars as { event, line, span, before, after } (keyOf(event))}
              <div role="listitem" class="bar" style:--line={line}>
                <button
                  type="button"
                  class={{ before, after, chosen: keyOf(event) === chosen }}
                  style={colours(place(event))}
                  data-event={keyOf(event)}
                  aria-current={keyOf(event) === chosen ? "true" : undefined}
                  tabindex={span ? 0 : -1}
                  aria-label={words(event, day, before, after)}
                  onclick={() => {
                    open(event, day);
                  }}
                >
                  {#if span}
                    <span
                      class={["over", { "cancelled-bar": event.cancelled }]}
                      style:--span={span}
                    >
                      {#if event.birthday}
                        <Icon name="birthday" size="sm" />
                      {:else if isPrivate(place(event))}
                        <Icon name="lock" size="sm" />
                      {/if}
                      {#if event.cancelled}
                        <span class="strike">{event.title || t.untitled}</span>
                        <span class="cancelled-word">{t.cancelled}</span>
                      {:else}
                        {event.title || t.untitled}
                      {/if}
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
                  aria-label={t.hours.more(more, long(day))}
                  onclick={() => {
                    list(day);
                  }}
                >
                  +{more}
                </button>
              </div>
            {/if}
          </div>
          <!-- With the keyboard, New event starts on the chosen day. -->
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <div
            class="day"
            data-hours={day}
            onclick={(event) => {
              addAt(event, day);
            }}
          >
            {#if day === today}
              <div class="now" aria-hidden="true" style:--top={now}></div>
            {/if}
            {#each hours.blocks as { event, top, height, lane, lanes, before, after } (keyOf(event))}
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
                  class={{ before, after, chosen: keyOf(event) === chosen }}
                  style={colours(place(event))}
                  data-event={keyOf(event)}
                  aria-current={keyOf(event) === chosen ? "true" : undefined}
                  aria-label={words(event, day, before, after)}
                  onclick={() => {
                    open(event, day);
                  }}
                >
                  {@render face(event, day, height)}
                </button>
              </div>
            {/each}
            {#each hours.more as { top, height, lane, lanes, held } (top)}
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
                  data-held={held.map(keyOf).join("\n")}
                  aria-label={t.hours.more(held.length, long(day))}
                  onclick={() => {
                    list(day);
                  }}
                >
                  +{held.length}
                </button>
              </div>
            {/each}
          </div>
        </div>
      </div>
    {/each}
  </div>
  {#if later.keys.length}
    <div class="edge bottom">
      <Button size="sm" onclick={() => void reach(later)}>
        {t.hours.later(later.keys.length)}
      </Button>
    </div>
  {/if}
</div>

<style>
  .frame {
    position: relative;
    display: flex;
    flex: 1 1 384px;
    flex-direction: column;
    min-height: 384px;
  }
  /* Over the hours, so that nothing moves when it comes or goes. */
  .edge {
    position: absolute;
    z-index: 1;
    inset-inline: 0;
    display: flex;
    justify-content: center;
    margin-block: var(--space-1);
    pointer-events: none;
  }
  .edge :global(button) {
    box-shadow: var(--shadow-overlay);
    pointer-events: auto;
  }
  .edge.bottom {
    inset-block-end: 0;
  }
  .hours {
    /* What holds words grows with them, and is never smaller than at the normal size. In pixels:
       a browser with a larger font widens every `rem` too, and they would grow twice. */
    --grow: max(1, var(--text-scale, 1));
    --hour: calc(48px * var(--grow));
    --line-height: calc(28px * var(--grow));
    --head: calc(52px * var(--grow));
    display: flex;
    /* The columns are as high as a day, so that the row above the hours stays in view. */
    align-items: flex-start;
    flex: 1 1 384px;
    min-height: 384px;
    overflow: hidden auto;
    /* The levels of the days count only in here. */
    isolation: isolate;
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
    width: calc(56px + 44px * (var(--grow) - 1));
    color: var(--ink-muted);
  }
  .column {
    flex: 1 1 0;
    min-width: 0;
    border-inline-start: 1px solid var(--line);
  }
  .single {
    --head: 0rem;
  }
  /* The title of a bar lies over the days that follow, so each day is above the next one. */
  .head,
  .above {
    position: sticky;
    z-index: calc(2 + var(--after, 0));
    background: var(--surface);
  }
  .head {
    top: 0;
    height: var(--head);
  }
  .above {
    top: var(--head);
    height: calc(var(--lines) * var(--line-height));
    border-bottom: 1px solid var(--line);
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
    /* What stays in view above the hours does not cover the start of a linked event. */
    scroll-margin-top: calc(var(--head) + var(--lines) * var(--line-height));
  }
  button:hover {
    box-shadow: inset 0 0 0 1px var(--edge);
  }
  .chosen,
  .chosen:hover {
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  button:focus-visible {
    position: relative;
    z-index: 1;
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .name {
    display: grid;
    justify-items: center;
    align-content: end;
    padding: 0 0 var(--space-1);
    border: 0;
    border-radius: 0;
    background: none;
  }
  .name:hover {
    background: var(--surface-hover);
    box-shadow: none;
  }
  .name.selected {
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 2px var(--accent);
  }
  .name:focus-visible {
    box-shadow: var(--focus-ring);
  }
  .weekday {
    position: absolute;
    inset: var(--space-1) 0 auto;
    color: var(--ink-muted);
    text-align: center;
    pointer-events: none;
  }
  .number {
    min-width: max(var(--space-6), 1lh);
    border-radius: var(--radius-full);
    color: var(--ink);
    font: var(--type-label);
    text-align: center;
  }
  .today .number {
    background: var(--accent);
    color: var(--on-accent);
  }
  .text {
    display: grid;
    min-width: 0;
    padding-block: 2px;
    overflow-wrap: anywhere;
    hyphens: auto;
  }
  .text > span + span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  /* No room for a second line. */
  .text.short {
    display: block;
    padding-block: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .short > span + span {
    margin-inline-start: var(--space-2);
  }
  .title {
    font: var(--type-label);
  }
  .strike {
    text-decoration: line-through;
  }
  .cancelled-word {
    margin-inline-start: var(--space-1);
    color: var(--ink-muted);
    font: var(--type-meta);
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
    inset-block-start: 0;
    inset-inline-start: var(--space-2);
    width: calc(100% * var(--span) - var(--space-3));
    overflow: hidden;
    line-height: calc(var(--line-height) - 2px);
    text-overflow: ellipsis;
    white-space: nowrap;
    pointer-events: none;
  }
  .over.cancelled-bar {
    display: flex;
    align-items: center;
    gap: var(--space-1);
  }
  .over.cancelled-bar .strike {
    flex: 1 1 auto;
    min-width: 1.5em;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .over.cancelled-bar .cancelled-word {
    flex: 0 1 auto;
    min-width: 0;
    margin-inline-start: 0;
    overflow: hidden;
    text-overflow: ellipsis;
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
  /* Behind the events, so that it does not cross out their words. A dot at the edge is above them. */
  .now {
    position: absolute;
    inset-block-start: calc(var(--hour) * var(--top) / 60);
    inset-inline: 0 1px;
    border-block-start: 2px solid var(--danger);
    pointer-events: none;
  }
  .now::before {
    position: absolute;
    z-index: 1;
    inset-block-start: calc(-1px - var(--space-1));
    inset-inline-start: 0;
    width: var(--space-2);
    height: var(--space-2);
    border-radius: var(--radius-full);
    background: var(--danger);
    content: "";
  }
  /* The least block is half an hour: 44 pixels for a finger. */
  @media (pointer: coarse) {
    .single {
      --hour: max(88px, calc(48px * var(--grow)));
      --line-height: max(44px, calc(28px * var(--grow)));
    }
  }
</style>
