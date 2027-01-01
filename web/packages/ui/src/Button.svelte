<script lang="ts">
  import type { ButtonProps } from "./types.ts";

  let {
    variant = "secondary",
    size = "md",
    loading = false,
    type = "button",
    onclick,
    children,
    class: className,
    ...rest
  }: ButtonProps = $props();
</script>

<button
  {...rest}
  {type}
  class={["button", variant, size, className]}
  aria-busy={loading || undefined}
  aria-disabled={loading || undefined}
  onclick={(event) => {
    if (loading) event.preventDefault();
    else onclick?.(event);
  }}
>
  {#if loading}<span class="busy" aria-hidden="true"></span>{/if}
  {@render children()}
</button>

<style>
  .button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: var(--space-2);
    /* Grows with large text. As `auto` it would stretch in a row. */
    height: fit-content;
    min-height: var(--control-md);
    padding: 0 var(--space-4);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    color: var(--ink);
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
    cursor: pointer;
    transition: background-color var(--duration-fast) var(--easing-standard);
  }
  .button:hover:not(:disabled, [aria-disabled="true"]) {
    background: var(--surface-hover);
  }
  .button:active:not(:disabled, [aria-disabled="true"]) {
    filter: brightness(0.94);
  }
  .button:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .primary {
    border-color: var(--accent);
    background: var(--accent);
    color: var(--on-accent);
  }
  .primary:hover:not(:disabled, [aria-disabled="true"]) {
    background: var(--accent-hover);
  }
  .quiet {
    border-color: transparent;
    background: none;
  }
  .danger {
    border-color: var(--danger);
    background: var(--danger);
    color: var(--on-danger);
  }
  .danger:hover:not(:disabled, [aria-disabled="true"]) {
    background: var(--danger);
    filter: brightness(1.1);
  }
  .danger-outline {
    border-color: var(--danger);
    background: none;
    color: var(--danger);
  }
  .danger-outline:hover:not(:disabled, [aria-disabled="true"]) {
    background: var(--danger-soft);
  }
  .sm {
    min-height: var(--control-sm);
    padding: 0 var(--space-3);
  }
  .lg {
    min-height: var(--control-lg);
    padding: 0 var(--space-5);
  }
  .button:disabled,
  .button[aria-disabled="true"] {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
  .button[aria-busy="true"] {
    cursor: progress;
  }
  @media (pointer: coarse) {
    .button {
      min-height: var(--touch-target);
    }
  }
  .busy {
    width: var(--icon-sm);
    height: var(--icon-sm);
    border: 2px solid currentColor;
    border-right-color: transparent;
    border-radius: var(--radius-full);
    animation: spin calc(var(--duration-slow) * 3) linear infinite;
  }
  @keyframes pulse {
    50% {
      opacity: 0.4;
    }
  }
  @keyframes spin {
    to {
      transform: rotate(1turn);
    }
  }
  :global([data-motion="reduce"]) .button {
    transition: none;
  }
  :global([data-motion="reduce"]) .busy {
    animation: pulse calc(var(--duration-slow) * 6) var(--easing-standard)
      infinite;
  }
</style>
