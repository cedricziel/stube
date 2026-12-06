<script lang="ts">
  import { Icon } from "@stube/ui";
  import type { Space } from "./api.ts";

  let {
    spaces,
    current,
    onopen,
  }: {
    spaces: readonly Space[];
    /** The id of the space the window shows, if known. */
    current: string | null;
    onopen: (space: Space) => void;
  } = $props();
</script>

<nav class="sidebar" aria-label="Spaces">
  <ul>
    {#each spaces as space (space.id)}
      <li>
        <button
          type="button"
          aria-current={space.id === current || undefined}
          onclick={() => {
            onopen(space);
          }}
        >
          <Icon name={space.kind === "home" ? "household" : "folder"} />
          <span>{space.name ?? "Home"}</span>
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
