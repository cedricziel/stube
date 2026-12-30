<script lang="ts">
  import { Select, TextField } from "@stube/ui";
  import { OWN } from "./form.ts";
  import { texts } from "./texts/index.ts";
  import { labelWord } from "./words.ts";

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
  const t = texts().label;
  const options = $derived([
    ...known.map((value) => ({ value, label: labelWord(value, "") })),
    { value: OWN, label: t.ownWords },
    { value: "", label: t.none },
  ]);
</script>

<Select
  label={t.label}
  {options}
  {disabled}
  error={row.label === OWN ? undefined : error}
  bind:value={row.label}
/>
{#if row.label === OWN}
  <TextField
    label={t.own}
    bind:value={row.words}
    maxlength={64}
    autocomplete="off"
    {error}
  />
{/if}
