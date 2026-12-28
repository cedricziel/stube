<script lang="ts">
  import { Select, TextField } from "@stube/ui";
  import { OWN } from "./form.ts";
  import { capital } from "./words.ts";

  let {
    row = $bindable(),
    known,
    disabled,
    error,
  }: {
    row: { label: string; words: string };
    /** The labels that this kind of entry has. */
    known: readonly string[];
    disabled: boolean;
    error: string | undefined;
  } = $props();
  const options = $derived([
    ...known.map((value) => ({ value, label: capital(value) })),
    { value: OWN, label: "Own words" },
    { value: "", label: "No label" },
  ]);
</script>

<Select
  label="Label"
  {options}
  {disabled}
  error={row.label === OWN ? undefined : error}
  bind:value={row.label}
/>
{#if row.label === OWN}
  <TextField
    label="Own label"
    bind:value={row.words}
    maxlength={64}
    autocomplete="off"
    {error}
  />
{/if}
