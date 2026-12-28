<script lang="ts" generics="T extends { key: number; readable: boolean }">
  import { Button, IconButton } from "@stube/ui";
  import { tick, type Snippet } from "svelte";

  let {
    title,
    one,
    rows = $bindable(),
    disabled,
    add,
    row: fields,
  }: {
    title: string;
    /** What one of them is called. */
    one: string;
    rows: T[];
    disabled: boolean;
    /** A row to fill in. */
    add: () => T;
    row: Snippet<[T]>;
  } = $props();
  let place = $state<HTMLElement>();

  /** Puts the person into a row, or on the button when there is none. */
  async function focus(at: number) {
    await tick();
    const row = place?.querySelectorAll<HTMLElement>("[data-row]")[at];
    (
      row?.querySelector<HTMLElement>("input, textarea, button") ??
      place?.querySelector<HTMLElement>("[data-add] button")
    )?.focus();
  }
</script>

<section bind:this={place} aria-label={title}>
  <h3>{title}</h3>
  {#each rows as row, at (row.key)}
    {@const name = `${one} ${String(at + 1)}`}
    <div class="row" data-row role="group" aria-label={name}>
      <div class="fields">
        {#if row.readable}
          {@render fields(row)}
        {:else}
          <p>Saved by another app. Stube keeps it as it is.</p>
        {/if}
      </div>
      <span class="remove">
        <IconButton
          icon="trash"
          label={`Remove ${name.toLowerCase()}`}
          {disabled}
          onclick={() => {
            rows = rows.filter(({ key }) => key !== row.key);
            void focus(Math.min(at, rows.length - 1));
          }}
        />
      </span>
    </div>
  {/each}
  <span data-add>
    <Button
      size="sm"
      {disabled}
      onclick={() => {
        rows = [...rows, add()];
        void focus(rows.length - 1);
      }}
    >
      Add {one.toLowerCase()}
    </Button>
  </span>
</section>

<style>
  section {
    display: grid;
    gap: var(--space-3);
    min-inline-size: 0;
  }
  h3,
  p {
    margin: 0;
  }
  h3 {
    font: var(--type-label);
    color: var(--ink-muted);
  }
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: start;
    gap: var(--space-2);
    padding: var(--space-3);
    border: 1px solid var(--line);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
  }
  .fields {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(12rem, 100%), 1fr));
    align-items: start;
    gap: var(--space-3);
    min-inline-size: 0;
  }
  /* Beside the first field, below the line of its label. */
  .remove {
    padding-block-start: var(--space-5);
  }
  p {
    color: var(--ink-muted);
  }
</style>
