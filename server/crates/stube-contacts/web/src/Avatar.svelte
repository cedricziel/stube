<script lang="ts">
  import { Icon } from "@stube/ui";
  import { initials } from "./words.ts";

  let { name, large = false }: { name: string; large?: boolean } = $props();
  const letters = $derived(initials(name));
</script>

<span class="avatar" class:large aria-hidden="true">
  {#if letters}{letters}{:else}<Icon name="user" />{/if}
</span>

<style>
  .avatar {
    display: grid;
    flex: none;
    place-items: center;
    overflow: hidden;
    inline-size: var(--space-10);
    block-size: var(--space-10);
    border-radius: var(--radius-full);
    background: var(--accent-soft);
    color: var(--accent-ink);
    font: var(--type-label);
  }
  :global([aria-selected="true"]) .avatar {
    background: var(--surface-raised);
  }
  .large {
    inline-size: calc(var(--space-12) * 2);
    block-size: calc(var(--space-12) * 2);
    font: var(--type-display);
  }
</style>
