<script lang="ts" generics="T extends string">
  import { uiTexts } from "./texts/index.ts";
  import { isTypeAheadKey, TypeAhead } from "./focus.ts";
  import FieldError from "./FieldError.svelte";
  import Icon from "./Icon.svelte";

  interface Option {
    value: T;
    label: string;
    disabled?: boolean;
  }

  const t = uiTexts();

  let {
    label,
    hideLabel = false,
    options,
    value = $bindable(),
    placeholder = t.choose,
    disabled = false,
    error,
    onchange,
  }: {
    label: string;
    /** Keeps the label for assistive technology only, where the context already shows it. */
    hideLabel?: boolean;
    options: readonly Option[];
    value?: T | undefined;
    /** Shown while nothing is selected. */
    placeholder?: string;
    disabled?: boolean;
    /** An error tied to the combobox by `aria-describedby`. */
    error?: string | undefined;
    onchange?: (value: T) => void;
  } = $props();

  const id = $props.id();
  let open = $state(false);
  let active = $state(0);
  let combobox: HTMLElement | undefined = $state();
  const typeAhead = new TypeAhead();

  $effect(() => {
    if (open)
      document
        .getElementById(`${id}-option-${String(active)}`)
        ?.scrollIntoView({ block: "nearest" });
  });

  const selected = $derived(options.findIndex((o) => o.value === value));
  const enabled = $derived(
    options.flatMap((o, i) => (o.disabled === true ? [] : [i])),
  );

  function show(index = selected >= 0 ? selected : (enabled[0] ?? 0)): void {
    open = true;
    active = index;
  }

  function choose(index: number): void {
    const option = options[index];
    if (!option || option.disabled === true) return;
    open = false;
    combobox?.focus();
    if (option.value === value) return;
    value = option.value;
    onchange?.(option.value);
  }

  /** The enabled option `step` places after `active`, clamped to the ends. */
  function step(by: number): number {
    const at = enabled.indexOf(active);
    return (
      enabled[Math.min(Math.max(at + by, 0), enabled.length - 1)] ?? active
    );
  }

  function search(key: string): void {
    const typed = typeAhead.push(key);
    const match = enabled.find((i) =>
      options[i]?.label.toLowerCase().startsWith(typed),
    );
    if (match !== undefined) show(match);
  }

  function toggle(): void {
    if (disabled) return;
    if (open) open = false;
    else show();
  }

  function onkeydown(event: KeyboardEvent): void {
    if (disabled) return;
    const handled = (): void => {
      event.preventDefault();
    };
    switch (event.key) {
      case "ArrowDown":
        handled();
        if (open) active = step(1);
        else show();
        break;
      case "ArrowUp":
        handled();
        if (open) active = step(-1);
        else show();
        break;
      case "Home":
        handled();
        show(enabled[0] ?? 0);
        break;
      case "End":
        handled();
        show(enabled[enabled.length - 1] ?? 0);
        break;
      case " ":
      case "Enter":
        handled();
        // A space inside a type-ahead run is part of the label being typed.
        if (event.key === " " && typeAhead.running) search(" ");
        else if (open) choose(active);
        else show();
        break;
      case "Escape":
        if (open) {
          handled();
          open = false;
        }
        break;
      case "Tab":
        if (open) choose(active);
        break;
      default:
        if (isTypeAheadKey(event)) {
          handled();
          search(event.key);
        }
    }
  }
</script>

<div class="select">
  <span id="{id}-label" class={["label", { hidden: hideLabel }]}>{label}</span>
  <div
    bind:this={combobox}
    class="combobox"
    role="combobox"
    tabindex={disabled ? -1 : 0}
    aria-labelledby="{id}-label"
    aria-describedby={error === undefined ? undefined : `${id}-error`}
    aria-invalid={error === undefined ? undefined : true}
    aria-haspopup="listbox"
    aria-controls="{id}-listbox"
    aria-expanded={open}
    aria-disabled={disabled || undefined}
    aria-activedescendant={open ? `${id}-option-${String(active)}` : undefined}
    onclick={toggle}
    {onkeydown}
    onblur={() => {
      open = false;
    }}
  >
    <span class={{ placeholder: selected < 0 }}>
      {options[selected]?.label ?? placeholder}
    </span>
    <Icon name="chevron-down" size="sm" />
  </div>
  {#if open}
    <ul
      id="{id}-listbox"
      class="listbox"
      role="listbox"
      aria-labelledby="{id}-label"
      tabindex="-1"
      {onkeydown}
      onpointerdown={(event) => {
        // Keeps focus on the combobox, which owns the keyboard.
        event.preventDefault();
      }}
      onclick={(event) => {
        const option = (event.target as Element).closest("[data-index]");
        if (option) choose(Number(option.getAttribute("data-index")));
      }}
    >
      {#each options as option, i (option.value)}
        <li
          id="{id}-option-{i}"
          role="option"
          class={{ active: i === active }}
          aria-selected={option.value === value}
          aria-disabled={option.disabled === true || undefined}
          data-index={i}
          onpointermove={() => {
            if (option.disabled !== true) active = i;
          }}
        >
          {option.label}
        </li>
      {/each}
    </ul>
  {/if}
  {#if error !== undefined}<FieldError id="{id}-error" message={error} />{/if}
</div>

<style>
  .select {
    position: relative;
    display: grid;
    gap: var(--space-1);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    color: var(--ink);
  }
  .label {
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .label.hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .combobox {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    box-sizing: border-box;
    /* Grows with large text. As `auto` it would stretch in a row. */
    height: fit-content;
    min-height: var(--control-md);
    /* Words on two lines stay off the border. */
    padding: var(--space-1) var(--space-3);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    cursor: pointer;
  }
  .combobox:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .combobox[aria-disabled="true"] {
    opacity: var(--opacity-disabled);
    cursor: not-allowed;
  }
  .combobox > span {
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .placeholder {
    color: var(--ink-muted);
  }
  .listbox {
    position: absolute;
    top: 100%;
    right: 0;
    left: 0;
    z-index: var(--layer-menu);
    margin: var(--space-1) 0 0;
    padding: var(--space-1);
    border: 1px solid var(--edge);
    border-radius: var(--radius-md);
    background: var(--surface-raised);
    max-height: calc(var(--control-md) * 8);
    overflow-y: auto;
    box-shadow: var(--shadow-overlay);
    list-style: none;
  }
  [role="option"] {
    padding: var(--space-2) var(--space-3);
    border-radius: var(--radius-sm);
    cursor: pointer;
  }
  .active {
    background: var(--surface-hover);
  }
  [aria-selected="true"] {
    color: var(--accent-ink);
    font-weight: 600;
  }
  [aria-disabled="true"][role="option"] {
    color: var(--ink-disabled);
    cursor: not-allowed;
  }
  @media (pointer: coarse) {
    .combobox {
      min-height: var(--touch-target);
    }
    [role="option"] {
      display: flex;
      align-items: center;
      min-height: var(--touch-target);
    }
  }
</style>
