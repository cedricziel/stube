<script lang="ts">
  import { RadioGroup, Select } from "@stube/ui";
  import type { Calendar } from "./api.ts";

  let {
    label,
    places,
    value = $bindable(),
    disabled = false,
  }: {
    label: string;
    places: Calendar[];
    /** The ID of the calendar. */
    value: string;
    disabled?: boolean;
  } = $props();
  const options = $derived(
    places.map(({ id, name }) => ({ value: id, label: name, disabled })),
  );
</script>

<!-- A few can be read at a glance. Up to 22 would push the rest off the screen. -->
{#if places.length > 4}
  <Select {label} {options} {disabled} bind:value />
{:else}
  <RadioGroup legend={label} {options} bind:value />
{/if}
