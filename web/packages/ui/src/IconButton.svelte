<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { IconButtonProps } from "./types.ts";

  let {
    label,
    icon,
    size = "md",
    type = "button",
    class: className,
    face,
    ...rest
  }: IconButtonProps = $props();
</script>

<button
  {...rest}
  {type}
  class={["icon-button", size, className]}
  aria-label={label}
>
  {#if face}
    {@render face()}
  {:else}
    <Icon name={icon} size={size === "sm" ? "sm" : "md"} />
  {/if}
</button>

<style>
  .icon-button {
    display: inline-grid;
    place-items: center;
    width: var(--control-md);
    height: var(--control-md);
    padding: 0;
    border: none;
    border-radius: var(--radius-sm);
    background: none;
    color: var(--ink-muted);
    cursor: pointer;
    transition:
      background-color var(--duration-fast) var(--easing-standard),
      color var(--duration-fast) var(--easing-standard);
  }
  .icon-button:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--ink);
  }
  .icon-button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .icon-button:disabled {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
  .sm {
    width: var(--control-sm);
    height: var(--control-sm);
  }
  .lg {
    width: var(--control-lg);
    height: var(--control-lg);
  }
  :global([data-motion="reduce"]) .icon-button {
    transition: none;
  }
</style>
