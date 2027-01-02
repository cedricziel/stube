<script lang="ts">
  import { tick } from "svelte";
  import { Button, Icon, MenuButton } from "@stube/ui";
  import { photosTexts } from "./texts/index.ts";

  /** The filters of a narrow window: one button, and beside it the filter that is on. */
  let {
    options,
    value,
    onchange,
  }: {
    /** The first one is no filter. */
    options: readonly { value: string; label: string }[];
    value: string;
    onchange: (value: string) => void;
  } = $props();

  const texts = photosTexts();
  const chosen = $derived(
    options.slice(1).find((option) => option.value === value),
  );
  let root: HTMLElement | undefined = $state();

  /** The button itself, for a page whose photos have gone. */
  export const button = (): HTMLElement | null | undefined =>
    root?.querySelector<HTMLElement>("[aria-haspopup]");
</script>

<div class="filter" bind:this={root}>
  <MenuButton
    label={texts.timeline.filter}
    size="sm"
    items={options.map((option) => ({
      id: option.value,
      label: option.label,
      ...(option.value === value ? { icon: "check" as const } : {}),
      onselect: () => {
        onchange(option.value);
      },
    }))}
  />
  {#if chosen}
    <Button
      class="chosen"
      size="sm"
      aria-label={texts.timeline.removeFilter(chosen.label)}
      onclick={() => {
        onchange(options[0]?.value ?? "");
        // The chip is gone then.
        void tick().then(() => button()?.focus());
      }}
    >
      {chosen.label}<Icon name="close" size="sm" />
    </Button>
  {/if}
</div>

<style>
  .filter {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  .filter :global(.button) {
    white-space: nowrap;
  }
  .filter :global(.button.chosen) {
    gap: var(--space-1);
    border-color: var(--accent);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
</style>
