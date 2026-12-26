<script lang="ts">
  import { ProblemError } from "@stube/sdk";
  import { ICON_NAMES } from "@stube/tokens/icons";
  import type { Shell } from "../context/shell.ts";
  import { expectOk } from "../context/http.ts";
  import { Dialog, Icon, Spinner } from "@stube/ui";
  import { type LauncherApp, filterApps } from "./apps.ts";

  let {
    open = $bindable(false),
    apps,
    shell,
    onopen,
    fullscreen = false,
  }: {
    open?: boolean;
    apps: readonly LauncherApp[];
    shell: Pick<Shell, "api" | "objects">;
    /** Opens or focuses the chosen app. */
    onopen: (app: LauncherApp) => void;
    /** A full page with touch-sized rows, in compact mode. */
    fullscreen?: boolean;
  } = $props();

  const ALBUM = "photos/album";
  const id = $props.id();
  let query = $state("");
  let active = $state(0);
  interface Hit {
    id: string;
    type: string;
    title: string;
    icon: string;
    deep_link: string;
    snippet: string;
  }
  let results = $state<Hit[]>([]);
  /** Albums whose name matches, asked for on their own so photos cannot crowd them out. */
  let albums = $state<Hit[]>([]);
  let pending = $state(false);
  let failure = $state("");
  const matches = $derived(filterApps(apps, query));
  const options = $derived([...matches, ...albums, ...results]);
  const groupOf = (index: number) =>
    index < matches.length
      ? "Apps"
      : index < matches.length + albums.length
        ? "Albums"
        : "Results";
  const optionId = (index: number) => `${id}-option-${String(index)}`;
  const selected = $derived(options[active]);

  async function hits(
    params: Record<string, string>,
    signal: AbortSignal,
  ): Promise<Hit[]> {
    const query = new URLSearchParams(params);
    const response = await shell.api.fetch(
      `/api/v1/search?${query.toString()}`,
      { signal },
    );
    await expectOk(response, "Search");
    return ((await response.json()) as { items: Hit[] }).items;
  }

  async function search(text: string, signal: AbortSignal): Promise<void> {
    try {
      const [found, named] = await Promise.all([
        hits({ query: text, limit: "8" }, signal),
        // The group is an addition: without it the other results still show.
        hits({ query: text, type: ALBUM, limit: "4" }, signal).catch(
          (error: unknown) => {
            if (signal.aborted) throw error;
            return [];
          },
        ),
      ]);
      if (signal.aborted) return;
      albums = named.filter((hit) => hit.type === ALBUM);
      results = found.filter((hit) => hit.type !== ALBUM);
    } catch (error) {
      if (!signal.aborted)
        failure =
          error instanceof ProblemError
            ? error.title
            : "Search is unavailable.";
    } finally {
      if (!signal.aborted) pending = false;
    }
  }

  $effect(() => {
    const text = query.trim();
    results = [];
    albums = [];
    failure = "";
    const shouldSearch = open && Array.from(text).length >= 2;
    pending = shouldSearch;
    if (!shouldSearch) return;
    const controller = new AbortController();
    const timer = setTimeout(() => {
      void search(text, controller.signal);
    }, 200);
    return () => {
      clearTimeout(timer);
      controller.abort();
    };
  });

  let chosen: LauncherApp | Hit | null = null;

  function choose(item: LauncherApp | Hit | undefined): void {
    if (!item) return;
    chosen = item;
    open = false;
  }

  function onkeydown(event: KeyboardEvent): void {
    // Enter also confirms text an input method is composing.
    if (event.isComposing) return;
    const count = options.length;
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      if (count)
        active = (active + (event.key === "ArrowDown" ? 1 : count - 1)) % count;
      document
        .getElementById(optionId(active))
        ?.scrollIntoView({ block: "nearest" });
    } else if (event.key === "Enter") {
      choose(selected);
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
    if (app && "deep_link" in app) {
      const { id, type, deep_link } = app;
      void shell.objects.open({ id, type, deep_link });
    } else if (app) onopen(app);
  }}
>
  <input
    class="query"
    type="search"
    role="combobox"
    aria-label="Search apps and household content"
    aria-expanded={options.length > 0}
    aria-controls="{id}-apps"
    aria-autocomplete="list"
    aria-activedescendant={selected && optionId(active)}
    autocomplete="off"
    placeholder="Search apps and household content"
    bind:value={query}
    oninput={() => {
      active = 0;
    }}
    {onkeydown}
  />
  <ul
    id="{id}-apps"
    class:touch={fullscreen}
    role="listbox"
    aria-label="Apps and results"
  >
    {#each options as item, i (item.id)}
      {#if i === 0 || groupOf(i) !== groupOf(i - 1)}
        <li role="presentation" class="section">{groupOf(i)}</li>
      {/if}
      <!-- The combobox keeps focus and handles the keys. -->
      <li
        id={optionId(i)}
        role="option"
        aria-selected={i === active}
        onmousedown={(event) => {
          event.preventDefault();
          choose(item);
        }}
      >
        {#if "deep_link" in item}
          <Icon
            name={ICON_NAMES.find((name) => name === item.icon) ?? "search"}
          />
          <span class="hit">
            <span>{item.title}</span>
            {#if item.type === ALBUM}<span class="snippet">Album</span>
            {:else if item.snippet}<span class="snippet">
                {item.snippet.replaceAll(/<\/?b>/g, "")}
              </span>{/if}
          </span>
        {:else}
          <Icon name={item.icon} />
          {item.name}
        {/if}
      </li>
    {/each}
  </ul>
  <div role="status">
    {#if pending}
      <Spinner size="sm" label="Searching" />
    {:else if failure}
      <p class="empty">{failure}</p>
    {:else if !options.length}
      <p class="empty">No apps or results match “{query.trim()}”.</p>
    {/if}
  </div>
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

  .hit {
    font: var(--type-body-strong);
    display: grid;
    min-inline-size: 0;
    gap: var(--space-1);
  }

  .hit span {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }

  .snippet {
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--ink-muted);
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
