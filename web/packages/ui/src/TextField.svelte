<script lang="ts">
  import type { ProblemError } from "@stube/sdk";
  import type {
    HTMLInputAttributes,
    HTMLTextareaAttributes,
  } from "svelte/elements";
  import Icon from "./Icon.svelte";

  interface Props extends Omit<HTMLInputAttributes, "value" | "id" | "type"> {
    label: string;
    /** Only names the field for a screen reader, where a placeholder says it in sight. */
    hideLabel?: boolean;
    value?: string;
    /** Text-like types only: `bind:value` stays a string. */
    type?:
      | "text"
      | "email"
      | "url"
      | "search"
      | "tel"
      | "password"
      | "date"
      | "time";
    /** Takes text of several lines, this many of them in view. Not with a `type`. */
    rows?: number;
    /** Help text tied to the input by `aria-describedby`. */
    description?: string | undefined;
    /** An error to show; wins over one taken from `problem`. */
    error?: string | undefined;
    /** This field's JSON pointer in the request body, such as `/name`. */
    pointer?: string | undefined;
    /** A validation problem whose field error at `pointer` this field shows. */
    problem?: ProblemError | null | undefined;
  }

  let {
    label,
    hideLabel = false,
    value = $bindable(""),
    type = "text",
    rows,
    description,
    error,
    pointer,
    problem,
    class: className,
    "aria-describedby": callerDescribedBy,
    ...rest
  }: Props = $props();
  const id = $props.id();

  const message = $derived(
    error ??
      (pointer === undefined
        ? undefined
        : problem?.errors.find((e) => e.pointer === pointer)?.detail),
  );
  const describedBy = $derived(
    [
      callerDescribedBy ?? undefined,
      description === undefined ? undefined : `${id}-description`,
      message === undefined ? undefined : `${id}-error`,
    ]
      .filter((part) => part !== undefined)
      .join(" ") || undefined,
  );
</script>

<div class="field">
  <label for={id} class={{ hidden: hideLabel }}>{label}</label>
  {#if rows === undefined}
    <input
      {...rest}
      {id}
      {type}
      class={["input", className]}
      bind:value
      aria-invalid={message === undefined ? undefined : true}
      aria-describedby={describedBy}
    />
  {:else}
    <textarea
      {...rest as HTMLTextareaAttributes}
      {id}
      {rows}
      class={["input", "lines", className]}
      bind:value
      aria-invalid={message === undefined ? undefined : true}
      aria-describedby={describedBy}></textarea>
  {/if}
  {#if description !== undefined}
    <span id="{id}-description" class="description">{description}</span>
  {/if}
  {#if message !== undefined}
    <span id="{id}-error" class="error">
      <Icon name="error" size="sm" />{message}
    </span>
  {/if}
</div>

<style>
  .field {
    position: relative;
    display: grid;
    gap: var(--space-1);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
    color: var(--ink);
  }
  label {
    font: var(--type-label);
    letter-spacing: var(--type-label-tracking);
  }
  .hidden {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
    white-space: nowrap;
  }
  .input {
    box-sizing: border-box;
    min-width: 0;
    max-width: 100%;
    min-height: var(--control-md);
    padding: 0 var(--space-3);
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface-raised);
    color: var(--ink);
    font: var(--type-body);
    letter-spacing: var(--type-body-tracking);
  }
  /* With large text a date may be wider than its field. The year then takes the next line. */
  .input[type="date"]::-webkit-datetime-edit-fields-wrapper {
    display: flex;
    flex-wrap: wrap;
    white-space: pre;
  }
  .lines {
    padding-block: var(--space-2);
    resize: vertical;
  }
  /* Safari zooms in on a field with smaller letters, and the page jumps. */
  @media (pointer: coarse) {
    .input {
      min-height: var(--touch-target);
      font: var(--type-body-touch);
      letter-spacing: var(--type-body-touch-tracking);
    }
  }
  .input::placeholder {
    color: var(--ink-muted);
  }
  .input:focus-visible {
    outline: none;
    box-shadow: var(--focus-ring);
  }
  .input[aria-invalid="true"] {
    border-color: var(--danger);
  }
  .input:disabled {
    opacity: var(--opacity-disabled);
  }
  .description {
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--ink-muted);
  }
  .error {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
    color: var(--danger);
  }
</style>
