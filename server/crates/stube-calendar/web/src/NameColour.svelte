<script lang="ts">
  import type { ProblemError } from "@stube/sdk";
  import { RadioGroup, TextField, type Swatch } from "@stube/ui";
  import { texts } from "./texts/index.ts";

  let {
    name = $bindable(),
    colour = $bindable(),
    options,
    disabled = false,
    showName = true,
    nameError,
    refused,
  }: {
    name: string;
    colour: Swatch | "calendar";
    options: readonly {
      value: Swatch | "calendar";
      label: string;
      swatch: Swatch;
    }[];
    disabled?: boolean;
    showName?: boolean;
    nameError?: string | undefined;
    refused?: ProblemError | undefined;
  } = $props();

  const t = texts();
</script>

{#if showName}
  <TextField
    label={t.naming.name}
    bind:value={name}
    maxlength={60}
    autocomplete="off"
    error={nameError}
    pointer="/name"
    problem={refused}
    {disabled}
  />
{/if}
<RadioGroup
  legend={t.naming.colour}
  variant="chips"
  {options}
  bind:value={colour}
/>
