<script lang="ts">
  import type { Snippet } from "svelte";
  import Icon from "./Icon.svelte";
  import type { IconName } from "./types.ts";

  let {
    icon,
    title,
    description,
    tone = "accent",
    actions,
  }: {
    icon: IconName;
    title: string;
    description?: string | undefined;
    /** `danger` for problems; see `ProblemView`. */
    tone?: "accent" | "danger";
    /** Usually one `Button` that fills the view. */
    actions?: Snippet | undefined;
  } = $props();
  const id = $props.id();
</script>

<section class="empty" aria-labelledby="{id}-title">
  <span class="tile {tone}"><Icon name={icon} size="lg" /></span>
  <h2 id="{id}-title" class="title">{title}</h2>
  {#if description}
    <p class="description">{description}</p>
  {/if}
  {#if actions}
    <div class="actions">{@render actions()}</div>
  {/if}
</section>

<style>
  .empty {
    display: grid;
    justify-items: center;
    gap: var(--space-2);
    padding: var(--space-8) var(--space-6);
    text-align: center;
    color: var(--ink);
  }
  .tile {
    display: grid;
    place-items: center;
    width: var(--space-12);
    height: var(--space-12);
    margin-bottom: var(--space-2);
    border-radius: var(--radius-lg);
  }
  .accent {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .danger {
    background: var(--danger-soft);
    color: var(--danger);
  }
  .title {
    margin: 0;
    font: var(--type-title);
    letter-spacing: var(--type-title-tracking);
  }
  .description {
    margin: 0;
    max-width: 40ch;
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    color: var(--ink-muted);
  }
  .actions {
    display: flex;
    gap: var(--space-2);
    margin-top: var(--space-2);
  }
</style>
