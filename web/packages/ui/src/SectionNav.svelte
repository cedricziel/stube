<script lang="ts" generics="T extends string">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./types.ts";

  interface Section {
    readonly id: T;
    readonly label: string;
    /** Only beside the names of the sidebar. */
    readonly icon?: IconName;
  }

  let {
    label,
    sections,
    current,
    variant = "side",
    onselect,
    attach,
    mark,
    ...rest
  }: {
    /** Names the navigation. */
    label: string;
    sections: readonly Section[];
    /** The section on screen, if it is one of these. */
    current: string | null;
    /** `side`: a column of a wide window; `bar`: in the title line of a narrow one. */
    variant?: "side" | "bar";
    onselect: (id: T) => void;
    /** Runs for each button, e.g. to make it a drop target; a returned function cleans up. */
    attach?: ((el: HTMLElement, id: T) => (() => void) | undefined) | undefined;
    /** After a section's name, such as a count. */
    mark?: Snippet<[T]> | undefined;
    /** For the owner to find it by. */
    [data: `data-${string}`]: string | boolean;
  } = $props();
</script>

<nav
  {...rest}
  class={variant === "side" ? "sidebar" : "sections"}
  aria-label={label}
>
  <ul>
    {#each sections as section (section.id)}
      <li>
        <button
          type="button"
          data-section={section.id}
          aria-current={section.id === current ? "page" : undefined}
          {@attach (el: HTMLElement) => attach?.(el, section.id)}
          onclick={() => {
            onselect(section.id);
          }}
        >
          {#if variant === "side" && section.icon}<Icon
              name={section.icon}
            />{/if}
          <span>{section.label}</span>
          {@render mark?.(section.id)}
        </button>
      </li>
    {/each}
  </ul>
</nav>

<style>
  ul {
    display: flex;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  button {
    border: 1px solid transparent;
    border-radius: var(--radius-md);
    background: none;
    cursor: pointer;
  }
  button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .sidebar {
    padding: var(--space-3) var(--space-2);
    border-inline-end: 1px solid var(--line);
    background: var(--surface-sunken);
    overflow-y: auto;
  }
  .sidebar ul {
    flex-direction: column;
    gap: var(--space-1);
  }
  .sidebar button {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    inline-size: 100%;
    min-block-size: var(--control-md);
    padding: 0 calc(var(--space-3) - 1px);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
  }
  .sidebar button:hover {
    background: var(--surface-hover);
  }
  .sidebar button[aria-current] {
    background: var(--accent-soft);
    color: var(--accent-ink);
    font-weight: bold;
  }

  .sections {
    flex: none;
    max-inline-size: 100%;
    border-radius: var(--radius-md);
    background: var(--surface-sunken);
  }
  .sections ul {
    flex-wrap: wrap;
  }
  .sections button {
    position: relative;
    min-height: var(--touch-target);
    padding: 0 var(--space-2);
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    white-space: nowrap;
  }
  .sections button:hover {
    color: var(--ink);
  }
  .sections button[aria-current] {
    border-color: var(--line-strong);
    background: var(--surface-raised);
    color: var(--ink);
  }
</style>
