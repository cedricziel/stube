<script lang="ts" generics="T extends string">
  let {
    legend,
    options,
    value = $bindable(),
    name,
    onchange,
  }: {
    legend: string;
    options: readonly {
      value: T;
      label: string;
      description?: string;
      disabled?: boolean;
    }[];
    value?: T;
    /** The radios' form name; generated when not given. */
    name?: string;
    onchange?: (value: T) => void;
  } = $props();
  const id = $props.id();
</script>

<fieldset class="group" role="radiogroup" aria-labelledby="{id}-legend">
  <legend id="{id}-legend">{legend}</legend>
  {#each options as option, i (option.value)}
    <span class="row">
      <input
        id="{id}-{i}"
        type="radio"
        class="radio"
        name={name ?? id}
        value={option.value}
        checked={value === option.value}
        disabled={option.disabled}
        aria-describedby={option.description
          ? `${id}-${String(i)}-description`
          : undefined}
        onchange={() => {
          value = option.value;
          onchange?.(option.value);
        }}
      />
      <span class="text">
        <label for="{id}-{i}">{option.label}</label>
        {#if option.description}
          <span id="{id}-{i}-description" class="description">
            {option.description}
          </span>
        {/if}
      </span>
    </span>
  {/each}
</fieldset>

<style>
  .group {
    display: grid;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    border: none;
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    color: var(--ink);
  }
  legend {
    margin-bottom: var(--space-2);
    padding: 0;
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .row {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
  }
  .text {
    display: grid;
  }
  .description {
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--ink-muted);
  }
  .radio {
    appearance: none;
    display: inline-grid;
    place-items: center;
    flex: none;
    width: var(--space-5);
    height: var(--space-5);
    margin: 0;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-full);
    background: var(--surface-raised);
    cursor: pointer;
  }
  .radio:checked {
    border-color: var(--accent);
  }
  .radio:checked::after {
    content: "";
    width: var(--space-2);
    height: var(--space-2);
    border-radius: var(--radius-full);
    background: var(--accent);
  }
  .radio:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .radio:disabled {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
</style>
