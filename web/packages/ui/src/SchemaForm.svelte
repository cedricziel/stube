<script lang="ts">
  import { uiTexts } from "./texts/index.ts";
  import type { ProblemError } from "@stube/sdk";
  import Button from "./Button.svelte";
  import Checkbox from "./Checkbox.svelte";
  import FieldError from "./FieldError.svelte";
  import Icon from "./Icon.svelte";
  import {
    allFields,
    equal,
    fieldsOf,
    getAt,
    mergePatch,
    parseNumber,
    setAt,
    withDefaults,
    type Field,
    type JsonSchema,
  } from "./schema-form.ts";
  import Select from "./Select.svelte";
  import Switch from "./Switch.svelte";
  import TextField from "./TextField.svelte";

  const t = uiTexts();

  let {
    schema,
    value = {},
    readonly = false,
    problem,
    submitLabel = t.form.save,
    onsubmit,
  }: {
    /** An object schema; see design D21 for the keywords rendered as controls. */
    schema: JsonSchema;
    /** The current settings. Edits are kept until the form is re-created (`{#key}`). */
    value?: Readonly<Record<string, unknown>>;
    /** Shows the values without controls to change or send them. */
    readonly?: boolean;
    /** A `validation` problem whose field errors appear at their pointers. */
    problem?: ProblemError | null | undefined;
    submitLabel?: string;
    /** Receives the JSON Merge Patch of the changed keys, for a `PATCH` request. */
    onsubmit: (patch: Record<string, unknown>) => void;
  } = $props();

  const id = $props.id();
  // Plain copies: callers often hold settings in `$state`, whose proxies cannot be cloned.
  const plainSchema: JsonSchema = $derived($state.snapshot(schema));
  const fields = $derived(fieldsOf(plainSchema));
  const baseline = $derived(withDefaults(plainSchema, $state.snapshot(value)));
  const byPointer = $derived(
    new Map(allFields(fields).map((f) => [f.pointer, f])),
  );
  /** Edited values by pointer; undefined removes the key. Number fields keep their text. */
  let edits: Record<string, unknown> = $state({});

  const current = (pointer: string): unknown =>
    pointer in edits ? edits[pointer] : getAt(baseline, pointer);

  /** A text or number value as the input shows it. */
  const shown = (v: unknown): string =>
    typeof v === "string" || typeof v === "number" ? String(v) : "";

  const strings = (v: unknown): string[] =>
    Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : [];

  /** Records an edit, or drops it when it equals the stored value (absent counts as `empty`). */
  function edit(pointer: string, next: unknown, empty: unknown): void {
    if (equal(next, getAt(baseline, pointer) ?? empty))
      Reflect.deleteProperty(edits, pointer);
    else edits[pointer] = next;
  }

  /** Each problem error goes to the deepest field whose pointer contains it. */
  const errors = $derived.by(() => {
    const byField: Record<string, string[]> = {};
    const unmatched: string[] = [];
    for (const error of problem?.errors ?? []) {
      let owner: string | undefined;
      for (const pointer of byPointer.keys())
        if (
          (error.pointer === pointer ||
            error.pointer.startsWith(`${pointer}/`)) &&
          pointer.length > (owner?.length ?? -1)
        )
          owner = pointer;
      if (owner === undefined) unmatched.push(error.detail);
      else (byField[owner] ??= []).push(error.detail);
    }
    return { byField, unmatched };
  });

  const serverError = (pointer: string): string | undefined =>
    errors.byField[pointer]?.join(" ");

  /** Why a number field's text is not a valid value, if it is not. */
  function numberError(field: Field & { kind: "number" }): string | undefined {
    const text = edits[field.pointer];
    if (typeof text !== "string") return undefined;
    const n = parseNumber(text, field.integer);
    if (n === undefined) return undefined;
    if (Number.isNaN(n))
      return field.integer ? t.form.wholeNumber : t.form.number;
    if (field.minimum !== undefined && n < field.minimum)
      return t.form.atLeast(field.minimum);
    if (field.maximum !== undefined && n > field.maximum)
      return t.form.atMost(field.maximum);
    return undefined;
  }

  function submit(event: SubmitEvent): void {
    event.preventDefault();
    if (readonly) return;
    const after = structuredClone(baseline);
    const edited: Record<string, unknown> = $state.snapshot(edits);
    for (const [pointer, entry] of Object.entries(edited)) {
      const field = byPointer.get(pointer);
      if (field?.kind !== "number" || typeof entry !== "string") {
        setAt(after, pointer, entry);
        continue;
      }
      if (numberError(field) !== undefined) return;
      setAt(after, pointer, parseNumber(entry, field.integer));
    }
    onsubmit(mergePatch(baseline, after));
  }
</script>

{#snippet groupError(pointer: string)}
  {const message = $derived(serverError(pointer))}
  {#if message !== undefined}
    <FieldError id="{id}-{pointer}-error" {message} />
  {/if}
{/snippet}

{#snippet node(field: Field)}
  {const message = $derived(serverError(field.pointer))}
  {const groupProps = $derived({
    "aria-invalid": message === undefined ? undefined : true,
    "aria-describedby":
      message === undefined ? undefined : `${id}-${field.pointer}-error`,
  })}
  {#if field.kind === "object"}
    <fieldset class="group" {...groupProps}>
      <legend>{field.title}</legend>
      {#if field.description}<p class="description">{field.description}</p>{/if}
      {@render groupError(field.pointer)}
      {#each field.fields as child (child.pointer)}
        {@render node(child)}
      {/each}
    </fieldset>
  {:else if field.kind === "text"}
    <TextField
      label={field.title}
      description={field.description}
      type={field.format}
      value={shown(current(field.pointer))}
      {readonly}
      error={message}
      oninput={(event: Event) => {
        const text = (event.currentTarget as HTMLInputElement).value;
        // A cleared field keeps "" unless the key was absent; it never deletes the key.
        const stored = getAt(baseline, field.pointer);
        edit(
          field.pointer,
          text === "" && stored === undefined ? undefined : text,
          undefined,
        );
      }}
    />
  {:else if field.kind === "number"}
    <TextField
      label={field.title}
      description={field.description}
      inputmode={field.integer ? "numeric" : "decimal"}
      value={shown(current(field.pointer))}
      {readonly}
      error={numberError(field) ?? message}
      oninput={(event: Event) => {
        const text = (event.currentTarget as HTMLInputElement).value;
        if (parseNumber(text, field.integer) === getAt(baseline, field.pointer))
          Reflect.deleteProperty(edits, field.pointer);
        else edits[field.pointer] = text;
      }}
    />
  {:else if field.kind === "enum"}
    {const selected = $derived(current(field.pointer))}
    <Select
      label={field.title}
      options={field.options.map((option) => ({
        value: option,
        label: option,
      }))}
      value={typeof selected === "string" ? selected : undefined}
      disabled={readonly}
      error={message}
      onchange={(option: string) => {
        edit(field.pointer, option, undefined);
      }}
    />
  {:else if field.kind === "boolean"}
    <div class="control">
      <Switch
        label={field.title}
        checked={current(field.pointer) === true}
        disabled={readonly}
        error={message}
        onchange={(checked: boolean) => {
          edit(field.pointer, checked, false);
        }}
      />
      {#if field.description}<p class="description">{field.description}</p>{/if}
    </div>
  {:else if field.kind === "multi"}
    {const chosen = $derived(strings(current(field.pointer)))}
    <fieldset class="group" {...groupProps}>
      <legend>{field.title}</legend>
      {#each field.options as option (option)}
        <Checkbox
          label={option}
          checked={chosen.includes(option)}
          disabled={readonly}
          onchange={(checked: boolean) => {
            edit(
              field.pointer,
              checked
                ? [...chosen, option]
                : chosen.filter((c) => c !== option),
              [],
            );
          }}
        />
      {/each}
      {@render groupError(field.pointer)}
    </fieldset>
  {:else}
    <fieldset class="group" {...groupProps}>
      <legend>{field.title}</legend>
      <pre class="json">{JSON.stringify(
          current(field.pointer) ?? null,
          null,
          2,
        )}</pre>
      <p class="description">
        {t.form.apiOnly}
      </p>
      {@render groupError(field.pointer)}
    </fieldset>
  {/if}
{/snippet}

<form class="form" novalidate onsubmit={submit}>
  {#if problem}
    <div class="summary" role="alert">
      <p class="error"><Icon name="error" size="sm" />{problem.title}</p>
      {#if errors.unmatched.length > 0}
        <ul>
          {#each errors.unmatched as detail, i (i)}<li>{detail}</li>{/each}
        </ul>
      {/if}
    </div>
  {/if}
  {#each fields as field (field.pointer)}
    {@render node(field)}
  {/each}
  {#if !readonly}
    <div class="actions">
      <Button type="submit" variant="primary">{submitLabel}</Button>
    </div>
  {/if}
</form>

<style>
  .form,
  .group {
    display: grid;
    gap: var(--space-4);
  }
  .group {
    margin: 0;
    padding: 0;
    border: none;
  }
  legend {
    margin-bottom: var(--space-2);
    padding: 0;
    color: var(--ink);
    font: var(--type-heading);
    letter-spacing: var(--type-heading-tracking);
  }
  .control {
    display: grid;
    gap: var(--space-1);
  }
  .description {
    margin: 0;
    color: var(--ink-muted);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .error {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    margin: 0;
    color: var(--danger);
    font: var(--type-meta);
    letter-spacing: var(--type-meta-tracking);
  }
  .json {
    margin: 0;
    padding: var(--space-3);
    overflow-x: auto;
    border-radius: var(--radius-sm);
    background: var(--surface-sunken);
    color: var(--ink);
    font: var(--type-code);
    letter-spacing: var(--type-code-tracking);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
</style>
