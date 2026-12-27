<script
  lang="ts"
  generics="S extends { readonly path: string; readonly label: string }"
>
  import type { ModuleContext } from "@stube/sdk";
  import { tokens } from "@stube/tokens";
  import type { Snippet } from "svelte";

  let {
    ctx,
    label,
    sections,
    current,
    children,
  }: {
    ctx: ModuleContext;
    /** The navigation's accessible name. */
    label: string;
    sections: readonly S[];
    current: S;
    children: Snippet;
  } = $props();

  let container: HTMLElement;
  let narrow = $state(false);

  $effect(() => {
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry)
        narrow =
          entry.contentRect.width <
          Number.parseFloat(tokens.light["breakpoint-compact"]);
    });
    observer.observe(container);
    return () => {
      observer.disconnect();
    };
  });

  function go(event: MouseEvent, section: S): void {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)
      return;
    event.preventDefault();
    ctx.navigate(section.path);
  }
</script>

<div class="frame-container" bind:this={container}>
  <div class="frame" class:compact={narrow}>
    <nav aria-label={label}>
      <ul>
        {#each sections as section (section.path)}
          <li>
            <a
              href={ctx.basePath + section.path}
              aria-current={section === current ? "page" : undefined}
              onclick={(event) => {
                go(event, section);
              }}
            >
              {section.label}
            </a>
          </li>
        {/each}
      </ul>
    </nav>
    <div class="content">
      {@render children()}
    </div>
  </div>
</div>

<style>
  .frame-container {
    block-size: 100%;
    inline-size: 100%;
  }

  .frame {
    display: grid;
    grid-template-columns: minmax(10rem, 14rem) 1fr;
    block-size: 100%;
    color: var(--ink);
    background: var(--surface);
  }

  nav {
    padding: var(--space-3);
    background: var(--surface-sunken);
    border-inline-end: 1px solid var(--line);
    overflow: auto;
  }

  ul {
    display: grid;
    gap: var(--space-1);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  a {
    display: block;
    min-block-size: var(--target-min);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-decoration: none;
  }

  a:hover {
    background: var(--surface-hover);
  }

  a:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  a[aria-current="page"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  .content {
    padding: var(--space-6);
    overflow: auto;
  }

  .content > :global(h2:first-child) {
    margin-block: 0 var(--space-4);
  }

  .frame.compact {
    grid-template-columns: minmax(0, 1fr);
    /* A percentage limit on the navigation itself would resolve against its own row. */
    grid-template-rows: fit-content(50%) minmax(0, 1fr);
  }

  .frame.compact nav {
    border-block-end: 1px solid var(--line);
    border-inline-end: 0;
  }

  .frame.compact ul {
    display: flex;
    flex-wrap: wrap;
  }

  .frame.compact .content {
    min-inline-size: 0;
    padding: var(--space-4);
  }
</style>
