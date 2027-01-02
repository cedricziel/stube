<script lang="ts">
  import { Button, EmptyState, Icon } from "@stube/ui";
  import { onMount, type Snippet } from "svelte";
  import AppTile from "../apps/AppTile.svelte";
  import type { LauncherApp } from "../launcher/apps.ts";
  import { texts } from "../texts/index.ts";
  import type { Counts } from "./today.ts";

  const t = texts();

  let {
    apps,
    name,
    household,
    locale,
    today,
    onopen,
    parts,
  }: {
    /** The launcher's apps; module apps first, then system apps. */
    apps: readonly LauncherApp[];
    name: string;
    household: string;
    locale: string;
    /** How much there is today, once it is known. */
    today?: Counts | undefined;
    onopen: (app: LauncherApp) => void;
    /** What is read after Home shows, below the tiles so that they do not move. */
    parts?: Snippet;
  } = $props();

  const hasModules = $derived(apps.some((app) => app.module));
  const admin = $derived(apps.find((app) => app.id === "system:admin"));

  /** The device's clock, read again when the page comes back to the front. */
  let now = $state(new Date());
  onMount(() => {
    const read = (): void => {
      now = new Date();
    };
    document.addEventListener("visibilitychange", read);
    return () => {
      document.removeEventListener("visibilitychange", read);
    };
  });
  const has = (id: string) => apps.some((app) => app.id === id);
  /** The longest words there usually are; their room is kept, so that nothing moves. */
  const room = $derived(
    has("calendar") || has("tasks")
      ? t.home.today.line(has("calendar") ? 8 : 0, has("tasks") ? 8 : 0, true)
      : undefined,
  );
  let root = $state<HTMLElement>();
  function toToday(): void {
    const title = root?.querySelector<HTMLElement>("[data-today] h2");
    title?.scrollIntoView({ block: "start" });
    title?.focus({ preventScroll: true });
  }
  const greeting = $derived.by(() => {
    const hour = now.getHours();
    const part =
      hour < 12 ? "morning" : hour < 18 ? "afternoon" : ("evening" as const);
    return name ? t.home[part].named(name) : t.home[part].plain;
  });
  const date = $derived(
    new Intl.DateTimeFormat(locale, {
      weekday: "long",
      day: "numeric",
      month: "long",
    }).format(now),
  );
</script>

<div class="home" data-home bind:this={root}>
  <div class="column">
    <header>
      <h1 tabindex="-1" data-home-heading>{greeting}</h1>
      <p class="where">
        <span>{date}</span>
        <span class="household">
          <Icon name="household" size="sm" />{household}
        </span>
        {#if room}
          <span class="today" data-room={room}>
            {#if today}
              <button type="button" class="line" onclick={toToday}>
                {t.home.today.line(today.calendar, today.tasks, today.late)}
              </button>
            {/if}
          </span>
        {/if}
      </p>
    </header>
    {#if hasModules}
      <ul aria-label={t.common.apps}>
        {#each apps as app (app.id)}
          <li>
            <button
              type="button"
              onclick={() => {
                onopen(app);
              }}
            >
              <AppTile app={app.module?.id ?? app.id} icon={app.icon} large />
              <span class="name">{app.name}</span>
            </button>
          </li>
        {/each}
      </ul>
    {:else if admin}
      <EmptyState
        icon="admin"
        title={t.desktop.noApps}
        description={t.desktop.noAppsAdmin}
      >
        {#snippet actions()}
          <Button
            onclick={() => {
              onopen(admin);
            }}
          >
            {t.desktop.openAdmin}
          </Button>
        {/snippet}
      </EmptyState>
    {:else}
      <EmptyState
        icon="info"
        title={t.desktop.noApps}
        description={t.desktop.noAppsMember}
      />
    {/if}
    {#if parts}<div class="parts">{@render parts()}</div>{/if}
  </div>
</div>

<style>
  .home {
    position: absolute;
    inset: 0;
    overflow: hidden auto;
    background: var(--surface);
    color: var(--ink);
  }

  .column {
    display: flex;
    flex-direction: column;
    gap: var(--space-6);
    box-sizing: border-box;
    max-inline-size: calc(var(--space-16) * 16);
    margin-inline: auto;
    padding: var(--space-8) var(--space-4);
    overflow-wrap: anywhere;
  }

  /* Beside each other where there is room; one alone stays at the start. */
  .parts {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: var(--space-6);
  }

  h1 {
    margin: 0;
    font: var(--type-display);
    letter-spacing: var(--type-display-tracking);
  }

  h1:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .where {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-1) var(--space-3);
    margin: var(--space-1) 0 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  .household {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    min-inline-size: 0;
  }

  /* As much room as its words will need, before they are there. */
  .today {
    display: grid;
    min-inline-size: 0;
  }

  .today::before {
    content: attr(data-room) / "";
    visibility: hidden;
  }

  .today::before,
  .line {
    grid-area: 1 / 1;
  }

  ul {
    /* The names need wider cells as the text grows. */
    --grow: max(1, var(--text-scale, 1));
    display: grid;
    grid-template-columns: repeat(
      auto-fill,
      calc((var(--space-16) + var(--space-8)) * var(--grow))
    );
    gap: var(--space-4) var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
  }

  li {
    min-inline-size: 0;
  }

  /* Four to a row on a phone as in Hub, three where a long German name needs the width, and two
     with large text. */
  @media (max-width: 719px) {
    ul {
      grid-template-columns: repeat(
        auto-fill,
        minmax(
          min(
            calc(
              (var(--space-16) + var(--space-6) + var(--space-1)) * var(--grow)
            ),
            50%
          ),
          1fr
        )
      );
      column-gap: 0;
      margin-inline: calc(-1 * var(--space-2));
    }
  }

  li button {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    inline-size: 100%;
    padding: var(--space-1) 0;
    border: 0;
    border-radius: var(--radius-lg);
    background: none;
    color: inherit;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    cursor: pointer;
  }

  .line {
    position: relative;
    justify-self: start;
    align-self: start;
    padding: 0;
    border: 0;
    background: none;
    color: var(--ink);
    font: inherit;
    text-align: start;
    text-decoration: underline;
    text-underline-offset: 0.2em;
    cursor: pointer;
  }

  /* A finger needs more than the height of a line. */
  .line::after {
    content: "";
    position: absolute;
    inset: calc(-1 * var(--space-3)) calc(-1 * var(--space-2));
  }

  li button:hover {
    background: var(--surface-hover);
  }

  button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .name {
    max-inline-size: 100%;
    text-align: center;
    hyphens: auto;
  }
</style>
