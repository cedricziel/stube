<script lang="ts">
  import FieldError from "./FieldError.svelte";
  let {
    label,
    description,
    checked = $bindable(false),
    disabled = false,
    error,
    onchange,
  }: {
    label: string;
    /** A line under the label, tied to the switch by `aria-describedby`. */
    description?: string | undefined;
    /** An error tied to the switch by `aria-describedby`. */
    error?: string | undefined;
    checked?: boolean;
    disabled?: boolean;
    /** Called with the new state after each toggle. */
    onchange?: (checked: boolean) => void;
  } = $props();
  const id = $props.id();
  const describedBy = $derived(
    [
      description === undefined ? "" : `${id}-description`,
      error === undefined ? "" : `${id}-error`,
    ]
      .join(" ")
      .trim() || undefined,
  );
</script>

<span class="row">
  <button
    {id}
    type="button"
    role="switch"
    class="switch"
    aria-checked={checked}
    aria-labelledby="{id}-label"
    aria-describedby={describedBy}
    aria-invalid={error === undefined ? undefined : true}
    {disabled}
    onclick={() => {
      checked = !checked;
      onchange?.(checked);
    }}
  >
    <span class="thumb"></span>
  </button>
  <label id="{id}-label" for={id}>{label}</label>
  {#if description !== undefined}
    <span id="{id}-description" class="description">{description}</span>
  {/if}
</span>
{#if error !== undefined}<FieldError id="{id}-error" message={error} />{/if}

<style>
  .row {
    display: inline-grid;
    grid-template-columns: auto 1fr;
    align-items: center;
    column-gap: var(--space-3);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    color: var(--ink);
  }
  .description {
    grid-column: 2;
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--ink-muted);
  }
  .switch {
    position: relative;
    flex: none;
    width: var(--space-10);
    height: var(--space-6);
    padding: 0;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-full);
    background: var(--surface-sunken);
    cursor: pointer;
    transition: background-color var(--duration-fast) var(--easing-standard);
  }
  .thumb {
    position: absolute;
    top: 2px;
    left: 2px;
    width: var(--space-4);
    height: var(--space-4);
    border-radius: var(--radius-full);
    background: var(--ink-muted);
    transition: transform var(--duration-fast) var(--easing-standard);
  }
  .switch[aria-checked="true"] {
    border-color: var(--accent);
    background: var(--accent);
  }
  .switch[aria-checked="true"] .thumb {
    background: var(--on-accent);
    transform: translateX(var(--space-4));
  }
  .switch:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .switch:disabled {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
  :global([data-motion="reduce"]) .switch,
  :global([data-motion="reduce"]) .thumb {
    transition: none;
  }
</style>
