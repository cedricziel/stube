<script lang="ts">
  import { Icon } from "@stube/ui";
  import type { RowSharing } from "./shared-column.ts";
  import { frameTexts } from "./texts/frame.ts";

  let { sharing }: { sharing: RowSharing | undefined } = $props();

  const { sharing: t } = frameTexts();
  const SHOWN = 3;
  /** The first letters of a name's first and last word. */
  const initials = (name: string): string => {
    const words = name.split(/\s+/).filter(Boolean);
    const ends = words.length > 1 ? [words[0], words.at(-1)] : [words[0]];
    return ends
      .map((word) => Array.from(word ?? "")[0] ?? "")
      .join("")
      .toLocaleUpperCase();
  };
  const listed = $derived(
    t.with(sharing?.people.map((who) => who.name) ?? []),
  );
  const more = $derived((sharing?.people.length ?? 0) - SHOWN);
</script>

<span class="shared">
  {#if !sharing}
    <span class="pending" aria-hidden="true">…</span>
    <span class="spoken">{t.loading}</span>
  {:else}
    {#if sharing.people.length > 0}
      <span class="circles" aria-hidden="true" title={listed}>
        {#each sharing.people.slice(0, SHOWN) as who (who.id)}
          <span class="circle">
            {#if who.household}
              <Icon name="household" size="sm" />
            {:else}
              <span data-initials>{initials(who.name)}</span>
            {/if}
          </span>
        {/each}
        {#if more > 0}<span class="circle">+{more}</span>{/if}
      </span>
      <span class="spoken">{listed}</span>
    {/if}
    {#if sharing.link}
      <span class="link" title={t.link}>
        <Icon name="link" size="sm" />
        <span class="spoken">{t.link}</span>
      </span>
    {/if}
  {/if}
</span>

<style>
  .shared {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-inline-size: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
  }

  .circles {
    display: flex;
  }

  .circle {
    display: grid;
    place-items: center;
    inline-size: var(--space-6);
    block-size: var(--space-6);
    border: 1px solid var(--surface);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-ink);
    font: var(--type-meta);
  }

  /* On a selected row the soft accent is the row's: the circle stands out from it. */
  :global([aria-selected="true"]) .circle {
    background: var(--surface-raised);
  }

  .circle + .circle {
    margin-inline-start: calc(-1 * var(--space-1));
  }

  .link {
    display: inline-flex;
  }

  .spoken {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
</style>
