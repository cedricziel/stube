<script
  lang="ts"
  generics="S extends {
    readonly path: string;
    readonly label: string;
    readonly group?: string;
    readonly icon?: IconName;
  }"
>
  import type { ModuleContext } from "@stube/sdk";
  import { tokens } from "@stube/tokens";
  import { Icon, textGrowth, type IconName } from "@stube/ui";
  import { type Snippet, untrack } from "svelte";

  let {
    ctx,
    label,
    sections,
    current,
    drill = false,
    root = false,
    children,
  }: {
    ctx: ModuleContext;
    /** The navigation's accessible name. */
    label: string;
    sections: readonly S[];
    current: S;
    /**
     * In a narrow window show the list at the root route and else only the section, with a
     * link back, in place of the links above the section.
     */
    drill?: boolean;
    /** Whether the route names no section. */
    root?: boolean;
    children: Snippet;
  } = $props();

  let container: HTMLElement;
  let narrow = $state(false);
  const id = $props.id();
  const single = $derived(drill && narrow);
  const listPage = $derived(single && root);
  const sectionPage = $derived(single && !root);
  /** Consecutive sections of one group, in the sections' order. */
  const groups = $derived(
    sections.reduce<{ name: string | undefined; sections: S[] }[]>(
      (all, section) => {
        const last = all.at(-1);
        if (last && last.name === section.group) last.sections.push(section);
        else all.push({ name: section.group, sections: [section] });
        return all;
      },
      [],
    ),
  );

  // Where one view replaces the other, focus would be left on nothing.
  let shown: { root: boolean; path: string } | undefined;
  $effect(() => {
    const next = { root, path: current.path };
    const last = shown;
    shown = next;
    if (!last || (last.root === next.root && last.path === next.path)) return;
    if (!untrack(() => single)) return;
    container
      .querySelector<HTMLElement>(
        next.root ? `a[data-path="${last.path}"]` : ".back",
      )
      ?.focus();
  });

  $effect(() => {
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry)
        narrow =
          entry.contentRect.width <
          Number.parseFloat(tokens.light["breakpoint-compact"]) * textGrowth();
    });
    observer.observe(container);
    return () => {
      observer.disconnect();
    };
  });

  function go(event: MouseEvent, path: string): void {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey)
      return;
    event.preventDefault();
    ctx.navigate(path);
  }
</script>

<div class="frame-container" bind:this={container}>
  <div class={["frame", { drill, compact: narrow && !drill, single }]}>
    {#if !sectionPage}
      <nav aria-label={label}>
        {#if listPage}
          <h2 class="type-title">{label}</h2>
        {/if}
        {#each groups as group, index (index)}
          {#if group.name}
            <p class="group type-meta" id="{id}-{String(index)}">
              {group.name}
            </p>
          {/if}
          <ul
            aria-labelledby={group.name ? `${id}-${String(index)}` : undefined}
          >
            {#each group.sections as section (section.path)}
              <li>
                <a
                  href={ctx.basePath + section.path}
                  data-path={section.path}
                  class={{ "with-icon": section.icon }}
                  aria-current={section === current && !listPage
                    ? "page"
                    : undefined}
                  onclick={(event) => {
                    go(event, section.path);
                  }}
                >
                  {#if section.icon}
                    <Icon name={section.icon} />
                  {/if}
                  <span>{section.label}</span>
                  {#if listPage}
                    <span class="onward"><Icon name="chevron-right" /></span>
                  {/if}
                </a>
              </li>
            {/each}
          </ul>
        {/each}
      </nav>
    {/if}
    <div class="content" hidden={listPage}>
      {#if sectionPage}
        <a
          class="back with-icon"
          href="{ctx.basePath}/"
          onclick={(event) => {
            go(event, "/");
          }}
        >
          <Icon name="chevron-left" />
          <span>{label}</span>
        </a>
      {/if}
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

  /* The parts of a section, for the frames that open them one at a time. */
  .drill .content > :global(*) {
    max-inline-size: 44rem;
  }

  .drill .content > :global(h2) {
    margin-block: 0 var(--space-1);
    overflow-wrap: anywhere;
  }

  .drill .content :global(.intro) {
    margin: 0 0 var(--space-4);
    color: var(--ink-muted);
  }

  .drill .content :global(.card) {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-3);
    align-content: start;
    min-inline-size: 0;
    overflow-wrap: anywhere;
    padding: var(--space-4);
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
  }

  /* With large text a very long word is wider than a phone. It breaks between syllables. */
  @supports (hyphenate-limit-chars: 16) {
    .drill .content :global(.card) {
      hyphens: auto;
      hyphenate-limit-chars: 16 4 4;
    }

    /* A hyphen would look like a part of an address. */
    .drill .content :global(.card li .muted) {
      hyphens: manual;
    }
  }

  .drill .content :global(.card :is(h3, p)) {
    margin: 0;
  }

  /* Long words and large text wrap inside a card instead of widening the page. */
  .drill .content :global(.card fieldset) {
    min-inline-size: 0;
  }

  .drill .content :global(.card li) {
    flex-wrap: wrap;
  }

  /* A row's words move its button below them before they are squeezed letter by letter. */
  .drill .content :global(.card li > :first-child) {
    flex: 1 1 8rem;
  }

  /* Not stat tiles, which their grid spaces. */
  .drill .content :global(.card ~ .card:not(.card .card, .stat)) {
    margin-block-start: var(--space-4);
  }

  .drill .content :global(.card.danger) {
    border-color: var(--danger);
  }

  .drill .content :global(.card li:last-child) {
    border-block-end: 0;
  }

  a.with-icon {
    display: flex;
    align-items: center;
    gap: var(--space-3);
  }

  .group {
    margin: var(--space-4) 0 var(--space-1);
    padding-inline: var(--space-3);
    color: var(--ink-muted);
  }

  .group:first-child {
    margin-block-start: 0;
  }

  .back {
    inline-size: fit-content;
    min-block-size: var(--touch-target);
    margin-block-end: var(--space-2);
    padding-inline: 0 var(--space-3);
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

  .frame.single {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: minmax(0, 1fr);
  }

  .single nav {
    padding: var(--space-4);
    border: 0;
  }

  .single nav h2 {
    margin-block: 0 var(--space-4);
  }

  .single ul {
    gap: 0;
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
  }

  .single li + li {
    border-block-start: 1px solid var(--line);
  }

  .single nav a {
    min-block-size: var(--touch-target);
    border-radius: 0;
  }

  /* Rows meet the card's corners, and keep the usual focus ring around them. */
  .single li:first-child a {
    border-start-start-radius: var(--radius-md);
    border-start-end-radius: var(--radius-md);
  }

  .single li:last-child a {
    border-end-start-radius: var(--radius-md);
    border-end-end-radius: var(--radius-md);
  }

  .onward {
    display: flex;
    margin-inline-start: auto;
    color: var(--ink-muted);
  }

  .single .content {
    min-inline-size: 0;
    padding: var(--space-4);
  }
</style>
