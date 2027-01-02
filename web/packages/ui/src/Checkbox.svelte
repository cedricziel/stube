<script lang="ts">
  import type { Swatch } from "./types.ts";

  let {
    label,
    hideLabel = false,
    description,
    checked = $bindable(false),
    indeterminate = $bindable(false),
    disabled = false,
    held = false,
    swatch,
    onchange,
    "aria-describedby": describedBy,
  }: {
    label: string;
    /** Only names the box for a screen reader, where its words stand beside it already. */
    hideLabel?: boolean;
    /** Extra text tied to the box by `aria-describedby`. */
    description?: string;
    checked?: boolean;
    /** Mixed state, for "select all" over a partial selection. */
    indeterminate?: boolean;
    disabled?: boolean;
    /** It cannot change now, and keeps the focus: what it asked for is being saved. */
    held?: boolean;
    /** The box has this colour, which belongs to what the label names. The tick stays the sign. */
    swatch?: Swatch | undefined;
    onchange?: (checked: boolean) => void;
    /** The id of words elsewhere that say more about it, in place of a `description`. */
    "aria-describedby"?: string | undefined;
  } = $props();
  const id = $props.id();
</script>

<span
  class={["row", { alone: hideLabel, swatch }]}
  style:--swatch={swatch ? `var(--swatch-${swatch})` : undefined}
>
  <input
    {id}
    type="checkbox"
    class="box"
    bind:checked
    bind:indeterminate
    {disabled}
    aria-disabled={held || undefined}
    onclick={(event) => {
      if (held) event.preventDefault();
    }}
    aria-label={hideLabel ? label : undefined}
    aria-describedby={description ? `${id}-description` : describedBy}
    onchange={() => onchange?.(checked)}
  />
  {#if !hideLabel || description}
    <span class="text">
      {#if !hideLabel}<label for={id}>{label}</label>{/if}
      {#if description}
        <span id="{id}-description" class="description">{description}</span>
      {/if}
    </span>
  {/if}
</span>

<style>
  .row {
    display: inline-flex;
    align-items: flex-start;
    gap: var(--space-2);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    color: var(--ink);
  }
  .text {
    display: grid;
  }
  .alone {
    position: relative;
    flex: none;
  }
  /* A box without words takes a finger or pointer around it itself. */
  .alone .box::before {
    content: "";
    position: absolute;
    inset: calc((var(--space-5) - var(--target-min)) / 2);
  }
  @media (pointer: coarse) {
    .alone .box::before {
      inset: calc((var(--space-5) - var(--touch-target)) / 2);
    }
  }
  .description {
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--ink-muted);
  }
  .box {
    appearance: none;
    display: inline-grid;
    place-items: center;
    flex: none;
    width: var(--space-5);
    height: var(--space-5);
    margin: 0;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-xs);
    background: var(--surface-raised);
    /* For the height of a line of the label, which `1lh` is below. */
    font: inherit;
    cursor: pointer;
  }
  /* In the middle of the first line of the label; at the normal size, 1px above it. */
  .row:not(.alone) .box {
    --beside: max(0px, calc((1lh - var(--space-5)) / 2 - 1px));
    margin-block-start: var(--beside);
  }
  .box:checked,
  .box:indeterminate {
    border-color: var(--accent);
    background: var(--accent);
  }
  .box:checked::after {
    content: "";
    width: var(--space-1);
    height: var(--space-2);
    margin-top: -2px;
    border: solid var(--on-accent);
    border-width: 0 2px 2px 0;
    transform: rotate(45deg);
  }
  .box:indeterminate::after {
    content: "";
    width: var(--space-2);
    height: 2px;
    background: var(--on-accent);
  }
  .swatch .box {
    border-color: var(--swatch);
  }
  .swatch .box:checked,
  .swatch .box:indeterminate {
    background: var(--swatch);
  }
  /* A list of these is for a finger too: the whole line is the target. */
  @media (pointer: coarse) {
    .swatch label {
      padding-block: var(--space-3);
    }
    .swatch:not(.alone) .box {
      margin-block-start: calc(var(--space-3) + var(--beside));
    }
  }
  .box:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .box:disabled {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
</style>
