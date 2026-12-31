<script lang="ts">
  import { Icon } from "@stube/ui";
  import type { Place } from "./places.ts";
  import { filesTexts } from "./texts/files.ts";

  let {
    places,
    current,
    onopen,
    attach,
  }: {
    places: readonly Place[];
    /** The key of the place the window shows, if known. */
    current: string | null;
    onopen: (place: Place) => void;
    /** Runs for each entry's button, e.g. to make it a drop target; a returned function cleans up. */
    attach?:
      ((el: HTMLElement, place: Place) => (() => void) | undefined) | undefined;
  } = $props();

  const t = filesTexts();
</script>

<nav class="sidebar" aria-label={t.places.title}>
  <ul>
    {#each places as place (place.key)}
      <li>
        <button
          type="button"
          aria-current={place.key === current ? "page" : undefined}
          {@attach (el: HTMLElement) => attach?.(el, place)}
          onclick={() => {
            onopen(place);
          }}
        >
          <Icon name={place.icon} />
          <span>{place.label}</span>
        </button>
      </li>
    {/each}
  </ul>
</nav>

<style>
  .sidebar {
    padding: var(--space-3) var(--space-2);
    border-inline-end: 1px solid var(--line);
    background: var(--surface-sunken);
    overflow-y: auto;
  }

  ul {
    display: grid;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  button {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    inline-size: 100%;
    min-block-size: var(--control-md);
    padding: 0 var(--space-3);
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }

  button:hover {
    background: var(--surface-hover);
  }

  button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  button[aria-current] {
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-weight: bold;
  }
</style>
