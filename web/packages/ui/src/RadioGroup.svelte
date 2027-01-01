<script lang="ts" generics="T extends string">
  import type { Swatch } from "./types.ts";

  let {
    legend,
    options,
    value = $bindable(),
    name,
    onchange,
    variant = "list",
  }: {
    legend: string;
    options: readonly {
      value: T;
      label: string;
      description?: string;
      disabled?: boolean;
      /** A dot in this colour before the label, which names it. */
      swatch?: Swatch;
    }[];
    value?: T;
    /** The radios' form name; generated when not given. */
    name?: string;
    onchange?: (value: T) => void;
    /** `chips`: a row of pills, for a filter; the legend is then the accessible name only. */
    variant?: "list" | "chips";
  } = $props();
  const id = $props.id();
</script>

<fieldset
  class={["group", { chips: variant === "chips" }]}
  role="radiogroup"
  aria-labelledby="{id}-legend"
>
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
        <label for="{id}-{i}">
          {#if option.swatch}<span
              class="swatch"
              style:background="var(--swatch-{option.swatch})"
            ></span>{/if}{option.label}
        </label>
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
  .swatch {
    display: inline-block;
    flex: none;
    width: var(--space-3);
    height: var(--space-3);
    margin-inline-end: var(--space-2);
    border-radius: var(--radius-full);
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
    /* For the height of a line of the label, which `1lh` is below. */
    font: inherit;
    cursor: pointer;
  }
  /* In the middle of the first line of the label; at the normal size, 1px above it. */
  .group:not(.chips) .radio {
    margin-block-start: max(0px, calc((1lh - var(--space-5)) / 2 - 1px));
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
  .chips {
    display: flex;
    flex-wrap: wrap;
  }
  .chips legend,
  .chips .radio {
    position: absolute;
    inline-size: 1px;
    block-size: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    opacity: 0;
  }
  .chips label {
    display: inline-flex;
    align-items: center;
    min-block-size: var(--control-sm);
    padding-inline: var(--space-3);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-full);
    cursor: pointer;
  }
  .chips .radio:checked + .text label {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-ink);
  }
  .chips .radio:focus-visible + .text label {
    box-shadow: var(--focus-ring);
  }
  @media (pointer: coarse) {
    .group:not(.chips) .row {
      min-block-size: var(--touch-target);
    }
    .group:not(.chips) .text {
      flex: 1;
      min-width: 0;
    }
    .group:not(.chips) label {
      padding-block: var(--space-3);
    }
    .group:not(.chips) .radio {
      margin-block-start: calc(
        var(--space-3) + max(0px, calc((1lh - var(--space-5)) / 2 - 1px))
      );
    }
    .chips label {
      min-block-size: var(--touch-target);
    }
  }
</style>
