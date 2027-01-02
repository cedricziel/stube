<script lang="ts">
  import { dayLabel } from "./timeline.ts";

  /** The title over the photos of a day; for the eye, as every photo's own name says its day. */
  let {
    date,
    locale,
    year = false,
    top,
    height,
    line,
    under = 0,
  }: {
    /** `YYYY-MM-DD`. */
    date: string;
    locale: string | undefined;
    year?: boolean;
    /** Where the day starts in its grid and how high it is, in px. */
    top: number;
    height: number;
    /** The height of the title in px. */
    line: number;
    /** What the title stays under while its day scrolls by, in px. */
    under?: number;
  } = $props();

  let room = $state(0);
  let needed = $state(0);
  const full = $derived(dayLabel(date, locale, year));
</script>

<div
  class="day"
  aria-hidden="true"
  style:top="{top}px"
  style:height="{height}px"
>
  <h3
    bind:clientWidth={room}
    style:inset-block-start="{under}px"
    style:line-height="{line}px"
    data-day-heading
  >
    {needed > room ? dayLabel(date, locale, year, "short") : full}
  </h3>
  <span class="measure" bind:clientWidth={needed}>{full}</span>
</div>

<style>
  .day {
    position: absolute;
    inset-inline: 0;
    /* What is measured makes nothing scroll; `hidden` would keep the title from staying in view. */
    overflow-x: clip;
    pointer-events: none;
  }
  h3,
  .measure {
    font: var(--type-body);
    font-weight: bold;
    white-space: nowrap;
  }
  h3 {
    position: sticky;
    z-index: 1;
    margin: 0;
    overflow: hidden;
    background: var(--surface);
    text-overflow: ellipsis;
  }
  .measure {
    position: absolute;
    visibility: hidden;
  }
</style>
