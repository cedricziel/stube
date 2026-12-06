<script lang="ts">
  import { Dialog, Icon } from "@stube/ui";
  import { type LauncherApp, filterApps } from "./apps.ts";

  let {
    open = $bindable(false),
    apps,
    onopen,
    fullscreen = false,
  }: {
    open?: boolean;
    apps: readonly LauncherApp[];
    /** Opens or focuses the chosen app. */
    onopen: (app: LauncherApp) => void;
    /** A full page with touch-sized rows, in compact mode. */
    fullscreen?: boolean;
  } = $props();

  const id = $props.id();
  let query = $state("");
  let active = $state(0);
  const matches = $derived(filterApps(apps, query));
  const optionId = (app: LauncherApp) => `${id}-${app.id}`;
  const activeApp = $derived(matches[active]);

  /** The chosen app; it opens once the dialog has closed and given focus back. */
  let chosen: LauncherApp | null = null;

  function choose(app: LauncherApp | undefined): void {
    if (!app) return;
    chosen = app;
    open = false;
  }

  function onkeydown(event: KeyboardEvent): void {
    // Enter also confirms text an input method is composing.
    if (event.isComposing) return;
    const count = matches.length;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      if (count)
        active = (active + (event.key === "ArrowDown" ? 1 : count - 1)) % count;
    } else if (event.key === "Enter") {
      choose(activeApp);
    } else if (event.key === "Escape") {
      // A search field would only clear itself.
      open = false;
    } else return;
    event.preventDefault();
  }
</script>

<Dialog
  bind:open
  {fullscreen}
  title="Launcher"
  onclose={() => {
    query = "";
    active = 0;
    // Opening after the dialog returned focus lets the new window take focus last.
    const app = chosen;
    chosen = null;
    if (app) onopen(app);
  }}
>
  <input
    class="query"
    type="search"
    role="combobox"
    aria-label="Search apps"
    aria-expanded={matches.length > 0}
    aria-controls="{id}-apps"
    aria-autocomplete="list"
    aria-activedescendant={activeApp && optionId(activeApp)}
    autocomplete="off"
    placeholder="Search apps"
    bind:value={query}
    oninput={() => {
      active = 0;
    }}
    {onkeydown}
  />
  <h3 id="{id}-apps-label" class="section">Apps</h3>
  <ul
    id="{id}-apps"
    class:touch={fullscreen}
    role="listbox"
    aria-labelledby="{id}-apps-label"
  >
    {#each matches as app, i (app.id)}
      <!-- The combobox keeps focus and handles the keys; pressing an option chooses it. -->
      <li
        id={optionId(app)}
        role="option"
        aria-selected={i === active}
        onmousedown={(event) => {
          event.preventDefault();
          choose(app);
        }}
      >
        <Icon name={app.icon} />
        {app.name}
      </li>
    {/each}
  </ul>
  {#if !matches.length}
    <p class="empty">No apps match “{query.trim()}”.</p>
  {/if}
</Dialog>

<style>
  .query {
    box-sizing: border-box;
    inline-size: 100%;
    block-size: var(--control-lg);
    padding: 0 var(--space-3);
    border: 1px solid var(--edge);
    border-radius: var(--radius-md);
    background: var(--surface);
    color: var(--ink);
    font: inherit;
  }

  .query:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .section {
    margin: var(--space-4) 0 var(--space-1);
    color: var(--ink-muted);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  [role="option"] {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-md);
    cursor: pointer;
  }

  .touch [role="option"] {
    min-block-size: var(--touch-target);
  }

  [role="option"]:hover {
    background: var(--surface-hover);
  }

  [aria-selected="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }

  .empty {
    margin: var(--space-2) 0 0;
    color: var(--ink-muted);
  }
</style>
