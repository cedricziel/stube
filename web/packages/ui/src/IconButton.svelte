<script lang="ts">
  import Icon from "./Icon.svelte";
  import Tooltip from "./Tooltip.svelte";
  import type { IconButtonProps, TriggerProps } from "./types.ts";

  let {
    label,
    tip = label,
    icon,
    size = "md",
    type = "button",
    class: className,
    face,
    caption,
    ...rest
  }: IconButtonProps = $props();
</script>

{#snippet button({ style, ...hover }: TriggerProps)}
  <button
    {...rest}
    {...hover}
    {type}
    class={["icon-button", size, { captioned: caption }, className]}
    aria-label={label}
  >
    <!-- The button itself may be the anchor of a menu already. -->
    <span class="face" {style}>
      {#if face}
        {@render face()}
      {:else}
        <Icon name={icon} size={size === "sm" ? "sm" : "md"} />
      {/if}
    </span>
    {#if caption}<span class="caption">{caption}</span>{/if}
  </button>
{/snippet}

<Tooltip text={tip} trigger={button} named={label.includes(tip)} />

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
  .face {
    display: grid;
    place-items: center;
    inline-size: 100%;
    block-size: 100%;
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
  .captioned {
    width: auto;
    height: auto;
    min-width: var(--touch-target);
    padding: var(--space-1) 0;
    gap: var(--space-1);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    white-space: nowrap;
  }
  .captioned .face {
    block-size: clamp(
      var(--space-10),
      calc(var(--space-8) * var(--text-scale, 1)),
      var(--touch-target)
    );
  }
  .icon-button[aria-current="true"] {
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  @media (pointer: coarse) {
    .icon-button:not(.captioned) {
      width: var(--touch-target);
      height: var(--touch-target);
    }
  }
  :global([data-motion="reduce"]) .icon-button {
    transition: none;
  }
</style>
