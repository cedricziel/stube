<script lang="ts">
  import Icon from "./Icon.svelte";
  import { uiTexts } from "./texts/index.ts";
  import type { BreadcrumbItem } from "./types.ts";

  const t = uiTexts();

  let {
    items,
    onnavigate,
    attach,
  }: {
    items: readonly BreadcrumbItem[];
    /**
     * Handles a plain click or Enter, for example with `ctx.navigate`; modified clicks keep
     * the browser's behaviour (new tab, new window).
     */
    onnavigate?: ((item: BreadcrumbItem) => void) | undefined;
    /**
     * Runs for each linked crumb's element, for example to make it a drop target; a returned
     * function runs when the crumb leaves the DOM.
     */
    attach?:
      | ((el: HTMLElement, item: BreadcrumbItem) => (() => void) | undefined)
      | undefined;
  } = $props();
</script>

<nav aria-label={t.breadcrumb} class="breadcrumbs">
  <ol>
    {#each items as item, i (i)}
      <li>
        {#if i > 0}<Icon name="chevron-right" size="sm" />{/if}
        {#if item.href !== undefined && i < items.length - 1}
          <a
            href={item.href}
            {@attach (el: HTMLElement) => attach?.(el, item)}
            onclick={(event) => {
              if (
                !onnavigate ||
                event.button !== 0 ||
                event.ctrlKey ||
                event.metaKey ||
                event.shiftKey ||
                event.altKey
              )
                return;
              event.preventDefault();
              onnavigate(item);
            }}
          >
            {item.label}
          </a>
        {:else}
          <span aria-current={i === items.length - 1 ? "page" : undefined}>
            {item.label}
          </span>
        {/if}
      </li>
    {/each}
  </ol>
</nav>

<style>
  ol {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    list-style: none;
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  li {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    color: var(--ink-muted);
    /* A word wider than the path breaks; it would push the page wider. */
    overflow-wrap: anywhere;
  }
  a {
    border-radius: var(--radius-xs);
    color: var(--ink-muted);
    text-decoration: none;
  }
  a:hover {
    color: var(--ink);
    text-decoration: underline;
  }
  a:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  [aria-current="page"] {
    color: var(--ink);
    font-weight: 600;
  }
</style>
