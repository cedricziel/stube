<script lang="ts">
  import { Icon } from "@stube/ui";
  import type { IconName } from "@stube/tokens/icons";
  import type { Snippet } from "svelte";

  export interface Row {
    readonly id: string;
    readonly icon: IconName;
    readonly name: string;
    /** What is said about it, in muted words below the name. */
    readonly about: string;
    /** The first of these words, in the colour of something late. */
    readonly late?: string | undefined;
  }

  let {
    part,
    title,
    rows,
    onopen,
    more,
  }: {
    /** Names the part in the page. */
    part: string;
    title: string;
    rows: readonly Row[];
    onopen: (id: string) => void;
    /** What follows the rows. */
    more?: Snippet;
  } = $props();
</script>

<section aria-labelledby="home-{part}" {...{ [`data-${part}`]: true }}>
  <h2 id="home-{part}" tabindex="-1">{title}</h2>
  <ul>
    {#each rows as row (row.id)}
      <li>
        <button
          type="button"
          onclick={() => {
            onopen(row.id);
          }}
        >
          <Icon name={row.icon} />
          <span class="words">
            <span class="name">{row.name}</span>
            <span class="about">
              {#if row.late}<span class="late">{row.late}</span>{/if}
              {row.about}
            </span>
          </span>
        </button>
      </li>
    {/each}
  </ul>
  {#if more}<div class="more">{@render more()}</div>{/if}
</section>

<style>
  section {
    inline-size: min(100%, calc(var(--space-16) * 7.5));
  }

  h2 {
    margin: 0 0 var(--space-2);
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }

  h2:focus {
    outline: none;
  }

  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }

  button {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    inline-size: 100%;
    min-block-size: var(--touch-target);
    padding: var(--space-2) 0;
    border: 0;
    border-radius: var(--radius-md);
    background: none;
    color: inherit;
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    text-align: start;
    cursor: pointer;
  }

  button:hover {
    background: var(--surface-hover);
  }

  button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }

  .words {
    display: flex;
    flex-direction: column;
    min-inline-size: 0;
  }

  .about {
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }

  /* The quiet buttons' words stand below the names. */
  .more {
    display: flex;
    flex-wrap: wrap;
    margin-inline-start: var(--space-4);
  }

  .late {
    color: var(--danger);
  }
</style>
