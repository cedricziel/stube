<script lang="ts">
  import { Icon } from "@stube/ui";
  import type { Place } from "./places.ts";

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
</script>

<nav class="sidebar" aria-label="Places">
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
    padding: var(--space-2);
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
    gap: var(--space-2);
    inline-size: 100%;
    padding: var(--space-2) var(--space-3);
    border: 0;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink);
    font: var(--type-body);
    text-align: start;
  }

  button:hover {
    background: var(--surface-hover);
  }

  button[aria-current] {
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-weight: 600;
  }
</style>
